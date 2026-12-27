//! Carries lobby messages between the game and the network, and keeps the other players' ghost cars loaded.

use crate::viewer::{self, Paths, World};
use game::persist::Persist;
use game::world_systems::run::lobby::{CarDents, Lobby, Msg, Out, Pose};
use game::world_systems::NetCmd;
use crate::play::later;
use crate::seats::Seat;
use game::Game;
use net::signaller::Token;
use net::{FireAuth, Net, NetEvent};
use render::car::CarSource;
use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

const POSE_EVERY_S: f64 = 1.0 / 30.0;
const DENTS_EVERY_S: f64 = 0.25;

#[derive(PartialEq)]
struct SentDents {
    dents: CarDents,
    to: Vec<String>,
    stage: usize,
}

#[derive(Default)]
pub struct Mp {
    net: Option<Net>,
    me: String,
    peers: Vec<String>,
    last_pose_s: f64,
    last_dents_s: f64,
    sent_dents: Option<SentDents>,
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
                Ok(Some((cfg, token, uid))) => {
                    let auth = FireAuth { cfg, token: Token::new(&token), uid };
                    self.net = Some(match &cmd {
                        NetCmd::Join(code) => Net::join(code, auth),
                        _ => Net::host(auth),
                    });
                }
                Ok(None) => game.systems.net_cmd = Some(cmd),
                Err(why) => {
                    game.systems.fail_lobby(why);
                    game.systems.run_rev += 1;
                }
            },
            None => persist.cloud.forget_finished_sign_in(),
            _ => {}
        }
        if let Some(net) = &self.net {
            if let Some(token) = persist.cloud.multiplayer_token(net.uid()) {
                net.set_token(token);
            }
        }
        let events = self.net.as_mut().map(|n| n.poll()).unwrap_or_default();
        for ev in events {
            if !matches!(ev, NetEvent::Message(..)) {
                game.systems.run_rev += 1;
            }
            match ev {
                NetEvent::Ready { code, me, host } => {
                    game.systems.enter_lobby(if me == host { Lobby::host(&code, &me) } else { Lobby::guest(&code, &me, &host) });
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
                    deliver(game, &from, msg, now_s);
                }
                NetEvent::Failed(why) => {
                    game.systems.fail_lobby(why);
                    self.net = None;
                    self.drop_lobby(game);
                    return;
                }
            }
        }
        self.emit_pose(game, now_s);
        self.pump(game, seats, now_s);
        if let Some(net) = &mut self.net {
            net.set_open(game.systems.run().is_none());
        }
    }

    pub fn emit_pose(&mut self, game: &mut Game, now_s: f64) {
        if game.run_driving() && now_s - self.last_pose_s >= POSE_EVERY_S {
            self.last_pose_s = now_s;
            let pose = own_pose(game, &self.me);
            game.systems.net_out.push(Out::Send { to: None, msg: Msg::Pose(pose) });
            self.emit_dents(game, now_s);
        }
    }

    fn emit_dents(&mut self, game: &mut Game, now_s: f64) {
        let Some(lobby) = game.systems.lobby() else { return };
        if self.sent_dents.is_some() && now_s - self.last_dents_s < DENTS_EVERY_S {
            return;
        }
        let (bounds, cm) = game.car.damage.dents.pack();
        let news = SentDents { dents: CarDents { id: self.me.clone(), bounds, cm }, to: lobby.members().to_vec(), stage: game.systems.run().map_or(0, |r| r.k) };
        if self.sent_dents.as_ref() != Some(&news) {
            game.systems.net_out.push(Out::Send { to: None, msg: Msg::Dents(news.dents.clone()) });
            self.last_dents_s = now_s;
            self.sent_dents = Some(news);
        }
    }

    fn pump(&mut self, game: &mut Game, seats: &mut [Seat], now_s: f64) {
        for seat in seats.iter_mut() {
            seat.player.mp.now_s = now_s;
            if let Some(play) = &mut seat.player.play {
                seat.player.mp.emit_pose(&mut play.game, now_s);
            }
        }
        for _ in 0..4 {
            let mut moved = false;
            for o in std::mem::take(&mut game.systems.net_out) {
                let Out::Send { to, msg } = o else { continue };
                moved = true;
                let mut local = false;
                for seat in seats.iter_mut().filter(|s| to.as_ref().is_none_or(|t| *t == s.id)) {
                    local = true;
                    if let Some(game) = seat.player.game_mut() {
                        deliver(game, &self.me, msg.clone(), now_s);
                    }
                }
                if to.is_none() || !local {
                    self.send(to, &msg);
                }
            }
            for seat in seats.iter_mut() {
                let sent = seat.player.game_mut().map(|g| std::mem::take(&mut g.systems.net_out)).unwrap_or_default();
                for o in sent {
                    if let Out::Send { msg, .. } = o {
                        moved = true;
                        deliver(game, &seat.id, msg, now_s);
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
        self.sent_dents = None;
        game.systems.leave_lobby();
    }

    pub fn sync_players(&mut self, game: &Game, world: &mut World, paths: &Paths) {
        let remote = game.systems.remote();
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
                platform::warn(&format!("player car {id} ({model}): {e}"));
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

fn deliver(game: &mut Game, from: &str, msg: Msg, now_s: f64) {
    let takes = |id: &str| game.systems.lobby().is_some_and(|l| l.takes_car_update(from, id));
    match &msg {
        Msg::Pose(pose) if takes(&pose.id) => {
            if let Some(cars) = game.systems.remote_mut() {
                cars.entry(pose.id.clone()).or_default().push(pose.clone(), now_s);
            }
        }
        Msg::Dents(d) if takes(&d.id) => {
            if let (Some(dents), Some(cars)) = (physics::dents::Dents::unpack(d.bounds, &d.cm), game.systems.remote_mut()) {
                cars.entry(d.id.clone()).or_default().dents = dents;
            }
        }
        _ => {}
    }
    game.lobby_receive(from, msg);
}

fn own_pose(game: &Game, me: &str) -> Pose {
    let v = &game.car.vehicle;
    let o = v.transform.origin;
    let run = game.systems.run();
    Pose {
        id: me.to_string(),
        car: game::fitting::drawn_car(game),
        stage: run.map_or(0, |r| r.k),
        t: run.map_or(0.0, |r| r.elapsed_s),
        pos: [o.x, o.y, o.z],
        rot: physics::vehicle::quat_from_basis(&v.transform.basis),
        speed: v.linear_velocity.length(),
        steer: v.params.iter().zip(&v.wheels).find(|(p, _)| p.steers).map_or(0.0, |(p, w)| w.steering - game.car.damage.toe_of(&p.name) as f32),
        rpm: game.car.drivetrain.engine.rpm() as f32,
        redline: game.car.drivetrain.engine.config.redline_rpm as f32,
        throttle: game.car.drivetrain.engine.throttle as f32,
        gear: game.car.drivetrain.engine.gear,
        hp: (game.car.damage.hp / game.car.damage.max_hp.max(1.0)) as f32,
        brake: game.car.brake_lamp as f32,
        misfires: game.car.drivetrain.engine.misfire_count,
        limiter_cuts: game.car.drivetrain.engine.limiter_cut_count,
        nitrous: game.car.drivetrain.engine.nitrous_delivering,
        engine_from: game::fitting::swap_donor(&game.profile.owned).unwrap_or_default().to_string(),
        along_m: run.map(|r| r.along_m().round() as f32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;

    fn game() -> Game {
        let setup = synthetic_setup(&baseline_car(), &physics::testing::template());
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        Game::new(gw, car)
    }

    struct Offline;

    impl game::cloud::net::Transport for Offline {
        fn start(&self, _: game::cloud::net::Req) -> game::cloud::net::Poller {
            Box::new(|| Some(Err("down".into())))
        }
    }

    #[test]
    fn creating_a_lobby_offline_says_so_instead_of_waiting_for_ever() {
        let (mut g, mut mp) = (game(), Mp::default());
        let mut persist = Persist::new(std::rc::Rc::new(game::save::MemStore::default()), std::rc::Rc::new(Offline), game::cloud::codec::Config::new(false, "linux", false));
        g.systems.net_cmd = Some(NetCmd::Create);
        for frame in 0..600 {
            let now = 1000.0 + frame as f64 / 60.0;
            persist.frame(&mut g, now);
            mp.step(&mut g, &mut persist, now, &mut []);
        }
        assert!(g.systems.lobby_error().is_some_and(|e| e.contains("No connection")), "{:?}", g.systems.lobby_error());
        assert!(g.systems.net_cmd.is_none(), "the player decides whether to try again");
    }

    #[test]
    fn a_sign_in_that_fails_after_cancel_is_not_shown_at_the_next_create() {
        let (mut g, mut mp) = (game(), Mp::default());
        let mut persist = Persist::new(std::rc::Rc::new(game::save::MemStore::default()), std::rc::Rc::new(Offline), game::cloud::codec::Config::new(false, "linux", false));
        persist.frame(&mut g, 1000.0);
        g.systems.net_cmd = Some(NetCmd::Create);
        mp.step(&mut g, &mut persist, 1000.0, &mut []);
        g.systems.net_cmd = Some(NetCmd::Leave);
        mp.step(&mut g, &mut persist, 1000.0, &mut []);
        for frame in 1..60 {
            let now = 1000.0 + frame as f64 / 60.0;
            persist.frame(&mut g, now);
            mp.step(&mut g, &mut persist, now, &mut []);
        }
        g.systems.net_cmd = Some(NetCmd::Create);
        mp.step(&mut g, &mut persist, 1001.0, &mut []);
        assert_eq!(g.systems.lobby_error(), None);
        assert_eq!(g.systems.net_cmd, Some(NetCmd::Create), "the new attempt is still waiting for its own sign-in");
    }

    #[test]
    fn a_pose_or_dents_arriving_after_their_player_left_do_not_bring_the_car_back() {
        let pose = || Msg::Pose(Pose { id: "g1".into(), car: "c".into(), ..Pose::default() });
        let dents = || Msg::Dents(CarDents { id: "g1".into(), ..CarDents::default() });

        let mut host = game();
        host.systems.enter_lobby(Lobby::host("K7Q2", "h"));
        deliver(&mut host, "g1", Msg::Hello { version: game::world_systems::run::lobby::PROTOCOL, bake: String::new() }, 0.0);
        deliver(&mut host, "g1", pose(), 0.0);
        assert!(host.systems.remote().contains_key("g1"));
        deliver(&mut host, "g1", Msg::Leave, 0.1);
        deliver(&mut host, "g1", pose(), 0.2);
        deliver(&mut host, "g1", dents(), 0.2);
        assert!(host.systems.remote().is_empty());

        let mut guest = game();
        guest.systems.enter_lobby(Lobby::guest("K7Q2", "g2", "h"));
        let members = |ids: &[&str]| Msg::Members(ids.iter().map(|s| s.to_string()).collect());
        deliver(&mut guest, "h", members(&["h", "g1", "g2"]), 0.0);
        deliver(&mut guest, "h", pose(), 0.0);
        assert!(guest.systems.remote().contains_key("g1"));
        deliver(&mut guest, "h", members(&["h", "g2"]), 0.1);
        deliver(&mut guest, "h", pose(), 0.2);
        deliver(&mut guest, "h", dents(), 0.2);
        assert!(guest.systems.remote().is_empty());
        assert!(guest.systems.lobby().unwrap().poses().is_empty(), "nor can it be spectated");
    }

    #[test]
    fn a_pose_names_the_car_a_swapped_engine_came_from() {
        let mut g = game();
        g.profile.owned = game::fitting::record("own", &[]);
        assert_eq!(own_pose(&g, "h").engine_from, "");
        g.profile.owned = game::fitting::record("own", &[(game::fitting::swap_part("donor"), 1)]);
        assert_eq!(own_pose(&g, "h").engine_from, "donor");
    }

    #[test]
    fn a_pose_says_how_far_along_the_stage_the_car_is() {
        use game::world_systems::run::{stage::Stage, Params, Run};
        let mut g = game();
        assert_eq!(own_pose(&g, "h").along_m, None);
        let mut run = Run::new("a", "b", 1.0, 1, Params::from_config(&g.config));
        let line = (0..20).map(|i| [i as f32 * 10.0, 0.0]).collect();
        run.begin_stage(Stage { ids: (0..20).collect(), length_m: 190.0, line, exits: vec![] }, vec![1.0; 21]);
        run.progress = 5;
        g.systems.start_run(run);
        assert_eq!(own_pose(&g, "h").along_m, Some(50.0));
    }

    fn crumple(g: &mut Game) {
        let v = gdcompat::Vec3::new;
        let dcfg = g.car.dcfg.clone();
        g.car.damage.dent(physics::dents::Hit { at: v(-0.9, 0.0, -1.6), push: v(1.0, 0.0, 0.0) }, dcfg.impact_max_loss, &dcfg);
    }

    fn sent(g: &mut Game) -> Vec<Msg> {
        std::mem::take(&mut g.systems.net_out).into_iter().filter_map(|o| if let Out::Send { msg: msg @ Msg::Dents(_), .. } = o { Some(msg) } else { None }).collect()
    }

    #[test]
    fn dents_are_sent_once_per_change_and_again_when_someone_joins() {
        let (mut g, mut mp) = (game(), Mp::local("h"));
        g.systems.enter_lobby(Lobby::host("K7Q2", "h"));
        mp.emit_dents(&mut g, 0.0);
        assert_eq!(sent(&mut g).len(), 1);
        mp.emit_dents(&mut g, 1.0);
        assert!(sent(&mut g).is_empty());
        crumple(&mut g);
        mp.emit_dents(&mut g, 2.0);
        assert_eq!(sent(&mut g).len(), 1);
        g.lobby_receive("g1", Msg::Hello { version: game::world_systems::run::lobby::PROTOCOL, bake: String::new() });
        mp.emit_dents(&mut g, 3.0);
        assert_eq!(sent(&mut g).len(), 1, "the newcomer hasn't seen them");
        g.car.damage.repair();
        mp.emit_dents(&mut g, 4.0);
        assert!(matches!(&sent(&mut g)[..], [Msg::Dents(d)] if d.cm.is_empty()), "a repair is sent too");
    }

    #[test]
    fn a_players_dents_reach_the_other_games_copy_of_their_car() {
        let (mut a, mut b, mut mp) = (game(), game(), Mp::local("g1"));
        a.systems.enter_lobby(Lobby::guest("K7Q2", "g1", "h"));
        b.systems.enter_lobby(Lobby::host("K7Q2", "h"));
        let hello = Msg::Hello { version: game::world_systems::run::lobby::PROTOCOL, bake: String::new() };
        deliver(&mut b, "g1", hello, 0.0);
        crumple(&mut a);
        mp.emit_dents(&mut a, 0.0);
        let msg: Msg = serde_json::from_slice(&serde_json::to_vec(&sent(&mut a)[0]).unwrap()).unwrap();
        deliver(&mut b, "stranger", msg.clone(), 0.0);
        assert!(b.systems.remote().get("g1").is_none(), "only the player or the host may dent their car");
        deliver(&mut b, "g1", msg, 0.0);
        let at = gdcompat::Vec3::new(-0.7, 0.0, -1.5);
        assert!(b.systems.remote()["g1"].dents.sample(at).distance_to(a.car.damage.dents.sample(at)) < 0.01);
    }

    #[test]
    fn a_sent_steering_angle_leaves_out_the_bend_the_receiver_adds_itself() {
        let mut g = game();
        g.car.damage.wheel_toe = [0.2; 4];
        g.tick(&Default::default());
        assert!(own_pose(&g, "me").steer.abs() < 0.05, "{}", own_pose(&g, "me").steer);
    }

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
