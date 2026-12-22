//! Carries lobby messages between the game and the network, and keeps the other players' ghost cars loaded.

use crate::viewer::{self, Paths, World};
use game::persist::Persist;
use game::world_systems::run::lobby::{Lobby, Msg, Out, Pose};
use game::world_systems::NetCmd;
use crate::play::later;
use crate::seats::Seat;
use game::Game;
use net::{FireAuth, Net, NetEvent};
use render::car::CarSource;
use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

const POSE_EVERY_S: f64 = 1.0 / 30.0;

#[derive(Default)]
pub struct Mp {
    net: Option<Net>,
    me: String,
    peers: Vec<String>,
    last_pose_s: f64,
    pub(crate) now_s: f64,
    shown: BTreeMap<String, String>,
    loading: Option<(String, String, Receiver<Result<CarSource, String>>)>,
}

impl Mp {
    pub fn local(id: &str) -> Mp {
        Mp { me: id.to_string(), ..Mp::default() }
    }

    pub fn step(&mut self, game: &mut Game, persist: &mut Persist, now_s: f64, seats: &mut [Seat]) {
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
                None => game.systems.net_cmd = Some(cmd),
            },
            _ => {}
        }
        let events = self.net.as_mut().map(|n| n.poll()).unwrap_or_default();
        for ev in events {
            if !matches!(ev, NetEvent::Message(..)) {
                game.systems.run_rev += 1;
            }
            match ev {
                NetEvent::Ready { code, me, host } => {
                    game.systems.lobby = Some(if me == host { Lobby::host(&code, &me) } else { Lobby::guest(&code, &me, &host) });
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
                    deliver(game, &self.me, &from, msg, now_s);
                }
                NetEvent::Failed(why) => {
                    game.systems.lobby_error = Some(why);
                    self.net = None;
                    self.drop_lobby(game);
                    return;
                }
            }
        }
        self.emit_pose(game, now_s);
        self.pump(game, seats, now_s);
        if let Some(net) = &self.net {
            net.set_open(game.systems.run.is_none());
        }
    }

    pub fn emit_pose(&mut self, game: &mut Game, now_s: f64) {
        if game.run_driving() && now_s - self.last_pose_s >= POSE_EVERY_S {
            self.last_pose_s = now_s;
            let pose = own_pose(game, &self.me);
            game.systems.net_out.push(Out::Send { to: None, msg: Msg::Pose(pose) });
        }
    }

    fn pump(&mut self, game: &mut Game, seats: &mut [Seat], now_s: f64) {
        for seat in seats.iter_mut() {
            seat.mp.now_s = now_s;
            seat.mp.emit_pose(&mut seat.play.game, now_s);
        }
        for _ in 0..4 {
            let mut moved = false;
            for o in std::mem::take(&mut game.systems.net_out) {
                let Out::Send { to, msg } = o else { continue };
                moved = true;
                let mut local = false;
                for seat in seats.iter_mut().filter(|s| to.as_ref().is_none_or(|t| *t == s.id)) {
                    local = true;
                    deliver(&mut seat.play.game, &seat.id, &self.me, msg.clone(), now_s);
                }
                if to.is_none() || !local {
                    self.send(to, &msg);
                }
            }
            for seat in seats.iter_mut() {
                for o in std::mem::take(&mut seat.play.game.systems.net_out) {
                    if let Out::Send { msg, .. } = o {
                        moved = true;
                        deliver(game, &self.me, &seat.id, msg, now_s);
                    }
                }
            }
            if !moved {
                break;
            }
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

fn deliver(game: &mut Game, me: &str, from: &str, msg: Msg, now_s: f64) {
    if let Msg::Pose(pose) = &msg {
        if pose.id != me {
            game.systems.remote.entry(pose.id.clone()).or_default().push(pose.clone(), now_s);
        }
    }
    game.lobby_receive(from, msg);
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
        redline: game.car.drivetrain.engine.config.redline_rpm as f32,
        throttle: game.car.drivetrain.engine.throttle as f32,
        gear: game.car.drivetrain.engine.gear,
        hp: (game.car.damage.hp / game.car.damage.max_hp.max(1.0)) as f32,
        brake: game.car.brake_lamp as f32,
        misfires: game.car.drivetrain.engine.misfire_count,
        limiter_cuts: game.car.drivetrain.engine.limiter_cut_count,
        nitrous: game.car.drivetrain.engine.nitrous_delivering,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;

    #[test]
    fn a_pose_carries_the_engine_signals_ghost_effects_need() {
        let template = physics::testing::template();
        let setup = synthetic_setup(&baseline_car(), &template);
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut g = Game::new(gw, car);
        g.tick(&Default::default());
        let p = own_pose(&g, "me");
        assert_eq!(p.brake, g.car.brake_lamp as f32);
        assert_eq!(p.redline, g.car.drivetrain.engine.config.redline_rpm as f32);
        assert_eq!(p.misfires, g.car.drivetrain.engine.misfire_count);
        assert_eq!(p.limiter_cuts, g.car.drivetrain.engine.limiter_cut_count);
        assert_eq!(p.nitrous, g.car.drivetrain.engine.nitrous_delivering);
    }
}
