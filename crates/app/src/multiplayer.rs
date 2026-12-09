//! Carries lobby messages between the game and the network, and keeps the other players' ghost cars loaded.

use crate::viewer::{self, Paths, World};
use game::persist::Persist;
use game::world_systems::run::lobby::{Lobby, Msg, Out, Pose};
use game::world_systems::NetCmd;
use crate::play::later;
use game::Game;
use net::{FireAuth, Net, NetEvent};
use render::car::CarSource;
use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

const POSE_EVERY_S: f64 = 1.0 / 15.0;

#[derive(Default)]
pub struct Mp {
    net: Option<Net>,
    me: String,
    peers: Vec<String>,
    last_pose_s: f64,
    now_s: f64,
    /// The car model each player ghost shows, by peer id.
    shown: BTreeMap<String, String>,
    loading: Option<(String, String, Receiver<Result<CarSource, String>>)>,
}

impl Mp {
    /// One frame: start or leave a lobby when the menus ask, pass messages both ways, send this car's pose.
    pub fn step(&mut self, game: &mut Game, persist: &mut Persist, now_s: f64) {
        self.now_s = now_s;
        game.systems.net_now = now_s;
        match game.systems.net_cmd.take() {
            Some(NetCmd::Leave) => self.leave(game),
            Some(cmd) if self.net.is_none() => match persist.cloud.multiplayer_auth() {
                Some((cfg, id_token, uid)) => {
                    let auth = FireAuth { cfg, id_token, uid };
                    self.net = Some(match &cmd {
                        NetCmd::Join(code) => Net::join(code, auth),
                        _ => Net::host(auth),
                    });
                }
                // The guest sign-in hasn't landed yet: try again next frame.
                None => game.systems.net_cmd = Some(cmd),
            },
            _ => {}
        }
        let Some(net) = self.net.as_mut() else { return };
        for ev in net.poll() {
            // The menus only rebuild their page when this moves.
            if !matches!(ev, NetEvent::Message(..)) {
                game.systems.run_rev += 1;
            }
            match ev {
                NetEvent::Ready { code, me, host } => {
                    let level = game.run_level().level;
                    game.systems.lobby = Some(if me == host { Lobby::host(&code, &me, level) } else { Lobby::guest(&code, &me, &host, level) });
                    game.systems.lobby_pending = None;
                    self.me = me;
                }
                NetEvent::Joined(peer) => {
                    self.peers.push(peer.clone());
                    game.lobby_joined(&peer);
                }
                NetEvent::Left(peer) => {
                    self.peers.retain(|p| *p != peer);
                    game.lobby_left(&peer);
                }
                NetEvent::Message(from, bytes) => {
                    let Ok(msg) = serde_json::from_slice::<Msg>(&bytes) else { continue };
                    if let Msg::Pose(pose) = &msg {
                        if pose.id != self.me {
                            game.systems.remote.entry(pose.id.clone()).or_default().push(pose.clone(), now_s);
                        }
                    }
                    game.lobby_receive(&from, msg);
                }
                NetEvent::Failed(why) => {
                    game.systems.lobby_error = Some(why);
                    self.net = None;
                    self.drop_lobby(game);
                    return;
                }
            }
        }
        if game.run_driving() && now_s - self.last_pose_s >= POSE_EVERY_S {
            self.last_pose_s = now_s;
            let pose = own_pose(game, &self.me);
            game.systems.net_out.push(Out::Send { to: None, msg: Msg::Pose(pose) });
        }
        // The game handles lobby events itself (`lobby_flow`); only sends reach here.
        for o in std::mem::take(&mut game.systems.net_out) {
            if let Out::Send { to, msg } = o {
                self.send(to, &msg);
            }
        }
        if let Some(net) = &self.net {
            net.set_open(game.systems.run.is_none());
        }
    }

    fn send(&mut self, to: Option<String>, msg: &Msg) {
        let Some(net) = self.net.as_mut() else { return };
        let Ok(bytes) = serde_json::to_vec(msg) else { return };
        let reliable = !matches!(msg, Msg::Pose(_));
        for peer in to.map_or_else(|| self.peers.clone(), |p| vec![p]) {
            net.send(&peer, reliable, bytes.clone());
        }
    }

    fn leave(&mut self, game: &mut Game) {
        self.send(None, &Msg::Leave);
        if let Some(net) = self.net.take() {
            net.leave();
        }
        self.drop_lobby(game);
    }

    fn drop_lobby(&mut self, game: &mut Game) {
        self.peers.clear();
        game.systems.lobby = None;
        game.systems.remote.clear();
    }

    /// Loads the model of each other player's car as their poses name it, and drops ghosts of players who left.
    pub fn sync_players(&mut self, game: &Game, world: &mut World, paths: &Paths) {
        let remote = &game.systems.remote;
        for id in world.player_ghost_ids().into_iter().filter(|id| !remote.contains_key(id)) {
            let _ = world.set_player_ghost_source(&id, None);
            self.shown.remove(&id);
        }
        if let Some((id, model, rx)) = &self.loading {
            let Ok(done) = rx.try_recv() else { return };
            let (id, model) = (id.clone(), model.clone());
            self.loading = None;
            if !remote.contains_key(&id) {
                return;
            }
            if let Err(e) = done.and_then(|src| world.set_player_ghost_source(&id, Some(&src))) {
                eprintln!("player car {id} ({model}): {e}");
            }
            self.shown.insert(id, model);
            return;
        }
        let want = remote.iter().find_map(|(id, track)| {
            let car = track.at(self.now_s)?.car;
            (!car.is_empty() && self.shown.get(id) != Some(&car)).then(|| (id.clone(), car))
        });
        if let Some((id, model)) = want {
            let (paths, m) = (paths.clone(), model.clone());
            self.loading = Some((id, model, later(async move { viewer::load_car_source(&paths, &m).await })));
        }
    }
}

fn own_pose(game: &Game, me: &str) -> Pose {
    let v = &game.car.vehicle;
    let o = v.transform.origin;
    let run = game.systems.run.as_ref();
    Pose {
        id: me.to_string(),
        car: game::fitting::drawn_car(game),
        stage: run.map_or(0, |r| r.k),
        t: run.map_or(0.0, |r| r.elapsed_s),
        pos: [o.x, o.y, o.z],
        rot: physics::vehicle::quat_from_basis(&v.transform.basis),
        speed: v.linear_velocity.length(),
        steer: v.params.iter().zip(&v.wheels).find(|(p, _)| p.steers).map_or(0.0, |(_, w)| w.steering),
        rpm: game.car.drivetrain.engine.rpm() as f32,
        gear: game.car.drivetrain.engine.gear,
        hp: (game.car.damage.hp / game.car.damage.max_hp.max(1.0)) as f32,
    }
}

