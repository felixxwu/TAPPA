//! A multiplayer lobby's shared state: who is in it, the rally they race, and when each stage starts and ends.
//! Pure and network-free: messages come in, messages to send and events for the game go out. The host decides.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const PROTOCOL: u32 = 1;
pub const MAX_PLAYERS: usize = 4;
pub const WAIT_S: f64 = 30.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Msg {
    Hello { level: i64, version: u32 },
    Members(Vec<(String, i64)>),
    Refused(String),
    Propose { opponent: String, seed: u64 },
    Accept { car: String },
    Decline,
    Start,
    Ready { stage: usize },
    Go { stage: usize },
    Pose(Pose),
    Finished { id: String, stage: usize, beat: bool },
    GaveUp { id: String, stage: usize },
    Result { stage: usize, cleared: bool },
    Retry,
    Over,
    /// A player quit the rally but stays in the lobby: nothing waits for them again.
    QuitRally { id: String, stage: usize },
    Leave,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Pose {
    pub id: String,
    pub car: String,
    pub stage: usize,
    pub t: f64,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub speed: f32,
    pub steer: f32,
    /// The gauges a spectator sees: engine revs, gear (negative is reverse) and the share of health left.
    #[serde(default)]
    pub rpm: f32,
    #[serde(default)]
    pub gear: i32,
    #[serde(default)]
    pub hp: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// `to: None` sends to everyone this side is connected to.
    Send { to: Option<String>, msg: Msg },
    Event(Event),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Proposed { opponent: String, seed: u64 },
    Cancelled,
    Start { opponent: String, seed: u64 },
    Go { stage: usize },
    Result { stage: usize, cleared: bool },
    Retry,
    Over,
    Ended(String),
}

#[derive(Clone, Debug, Default)]
pub struct Lobby {
    code: String,
    me: String,
    host: String,
    level: i64,
    /// In join order; the host is first.
    members: Vec<(String, i64)>,
    offer: Option<(String, u64)>,
    accepted: BTreeSet<String>,
    /// Who the stage waits for: the members at `Start`, minus anyone who left.
    racers: Vec<String>,
    ready: BTreeSet<String>,
    ready_stage: usize,
    stage: usize,
    driving: bool,
    /// Each player done with the stage, and whether they beat the target.
    done: BTreeMap<String, bool>,
    first_finish: Option<f64>,
    poses: BTreeMap<String, Pose>,
}

fn send(to: Option<&str>, msg: Msg) -> Out {
    Out::Send { to: to.map(str::to_string), msg }
}

impl Lobby {
    pub fn host(code: &str, me: &str, level: i64) -> Lobby {
        Lobby::guest(code, me, me, level)
    }

    pub fn guest(code: &str, me: &str, host: &str, level: i64) -> Lobby {
        Lobby {
            code: code.to_string(),
            me: me.to_string(),
            host: host.to_string(),
            level,
            members: vec![(me.to_string(), level)],
            ..Lobby::default()
        }
    }

    pub fn is_host(&self) -> bool {
        self.me == self.host
    }

    pub fn count(&self) -> usize {
        self.members.len()
    }

    pub fn min_level(&self) -> i64 {
        self.members.iter().map(|m| m.1).min().unwrap_or(self.level)
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn joined(&mut self, peer: &str) -> Vec<Out> {
        if !self.is_host() && peer == self.host {
            return vec![send(Some(peer), Msg::Hello { level: self.level, version: PROTOCOL })];
        }
        vec![]
    }

    pub fn left(&mut self, peer: &str, now: f64) -> Vec<Out> {
        if !self.is_host() {
            return if peer == self.host { vec![Out::Event(Event::Ended("The host left".into()))] } else { vec![] };
        }
        if !self.members.iter().any(|m| m.0 == peer) {
            return vec![];
        }
        self.members.retain(|m| m.0 != peer);
        self.racers.retain(|r| r != peer);
        self.accepted.remove(peer);
        self.ready.remove(peer);
        self.poses.remove(peer);
        let mut out = vec![send(None, Msg::Members(self.members.clone()))];
        out.extend(self.check_start());
        out.extend(self.check_go());
        out.extend(self.settle(now));
        out
    }

    pub fn receive(&mut self, from: &str, msg: Msg, now: f64) -> Vec<Out> {
        if self.is_host() {
            self.host_receive(from, msg, now)
        } else {
            self.guest_receive(msg, now)
        }
    }

    fn host_receive(&mut self, from: &str, msg: Msg, now: f64) -> Vec<Out> {
        match msg {
            Msg::Hello { level, version } => {
                if version != PROTOCOL {
                    return vec![send(Some(from), Msg::Refused("Update the game to join".into()))];
                }
                match self.members.iter().position(|m| m.0 == from) {
                    Some(i) => self.members[i].1 = level,
                    None if self.members.len() >= MAX_PLAYERS => {
                        return vec![send(Some(from), Msg::Refused("Lobby is full".into()))];
                    }
                    None => self.members.push((from.to_string(), level)),
                }
                vec![send(None, Msg::Members(self.members.clone()))]
            }
            Msg::Accept { .. } => self.take_accept(from),
            Msg::Decline => self.decline(),
            Msg::Ready { stage } => self.take_ready(from, stage),
            Msg::Finished { stage, beat, .. } => self.record(from, stage, beat, true, now),
            Msg::GaveUp { stage, .. } => self.record(from, stage, false, false, now),
            Msg::Pose(pose) => {
                if pose.id == self.me {
                    return vec![];
                }
                let out = self
                    .members
                    .iter()
                    .filter(|m| m.0 != self.me && m.0 != from)
                    .map(|m| send(Some(&m.0), Msg::Pose(pose.clone())))
                    .collect();
                self.poses.insert(pose.id.clone(), pose);
                out
            }
            Msg::QuitRally { stage, .. } => self.drop_racer(from, stage, now),
            Msg::Leave => self.left(from, now),
            _ => vec![],
        }
    }

    fn guest_receive(&mut self, msg: Msg, now: f64) -> Vec<Out> {
        let event = match msg {
            Msg::Members(members) => {
                self.members = members;
                return vec![];
            }
            Msg::Refused(reason) => Event::Ended(reason),
            Msg::Propose { opponent, seed } => {
                self.offer = Some((opponent.clone(), seed));
                Event::Proposed { opponent, seed }
            }
            Msg::Decline => {
                self.offer = None;
                Event::Cancelled
            }
            Msg::Start => {
                let Some((opponent, seed)) = self.offer.take() else { return vec![] };
                self.racers = self.members.iter().map(|m| m.0.clone()).collect();
                Event::Start { opponent, seed }
            }
            Msg::Go { stage } => {
                self.begin_stage(stage);
                Event::Go { stage }
            }
            Msg::Finished { id, stage, beat } => {
                if self.driving && stage == self.stage {
                    self.done.insert(id, beat);
                    self.first_finish.get_or_insert(now);
                }
                return vec![];
            }
            Msg::GaveUp { id, stage } => {
                if self.driving && stage == self.stage {
                    self.done.insert(id, false);
                }
                return vec![];
            }
            Msg::Result { stage, cleared } => {
                self.driving = false;
                Event::Result { stage, cleared }
            }
            Msg::Retry => {
                self.driving = false;
                Event::Retry
            }
            Msg::Over => {
                self.end_rally();
                Event::Over
            }
            Msg::Pose(pose) => {
                if pose.id != self.me {
                    self.poses.insert(pose.id.clone(), pose);
                }
                return vec![];
            }
            Msg::QuitRally { id, .. } => {
                self.racers.retain(|r| *r != id);
                return vec![];
            }
            Msg::Leave => Event::Ended("The host left".into()),
            _ => return vec![],
        };
        vec![Out::Event(event)]
    }

    pub fn tick(&mut self, now: f64) -> Vec<Out> {
        self.settle(now)
    }

    pub fn propose(&mut self, opponent: &str, seed: u64) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        self.offer = Some((opponent.to_string(), seed));
        self.accepted.clear();
        self.broadcast(
            Msg::Propose { opponent: opponent.to_string(), seed },
            Event::Proposed { opponent: opponent.to_string(), seed },
        )
    }

    pub fn accept(&mut self, car: &str) -> Vec<Out> {
        if !self.is_host() {
            return vec![send(Some(&self.host), Msg::Accept { car: car.to_string() })];
        }
        let me = self.me.clone();
        self.take_accept(&me)
    }

    pub fn decline(&mut self) -> Vec<Out> {
        if !self.is_host() {
            return vec![send(Some(&self.host), Msg::Decline)];
        }
        if self.offer.take().is_none() {
            return vec![];
        }
        self.broadcast(Msg::Decline, Event::Cancelled)
    }

    pub fn ready(&mut self, stage: usize) -> Vec<Out> {
        if !self.is_host() {
            return vec![send(Some(&self.host), Msg::Ready { stage })];
        }
        let me = self.me.clone();
        self.take_ready(&me, stage)
    }

    pub fn finished(&mut self, stage: usize, beat: bool, now: f64) -> Vec<Out> {
        let me = self.me.clone();
        if self.is_host() {
            return self.record(&me, stage, beat, true, now);
        }
        if self.driving && stage == self.stage {
            self.done.insert(me, beat);
            self.first_finish.get_or_insert(now);
        }
        vec![send(Some(&self.host), Msg::Finished { id: self.me.clone(), stage, beat })]
    }

    pub fn gave_up(&mut self, stage: usize, now: f64) -> Vec<Out> {
        let me = self.me.clone();
        if self.is_host() {
            return self.record(&me, stage, false, false, now);
        }
        if self.driving && stage == self.stage {
            self.done.insert(me, false);
        }
        vec![send(Some(&self.host), Msg::GaveUp { id: self.me.clone(), stage })]
    }

    /// This player quits the rally but stays in the lobby. The host quitting ends the rally for everyone.
    pub fn quit_rally(&mut self, stage: usize) -> Vec<Out> {
        if self.is_host() {
            return self.over();
        }
        self.racers.retain(|r| *r != self.me);
        vec![send(Some(&self.host), Msg::QuitRally { id: self.me.clone(), stage })]
    }

    pub fn retry(&mut self) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        self.driving = false;
        self.broadcast(Msg::Retry, Event::Retry)
    }

    pub fn over(&mut self) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        self.end_rally();
        self.broadcast(Msg::Over, Event::Over)
    }

    pub fn leave(&mut self) -> Vec<Out> {
        vec![send(if self.is_host() { None } else { Some(&self.host) }, Msg::Leave)]
    }

    pub fn poses(&self) -> Vec<&Pose> {
        self.poses.values().collect()
    }

    pub fn still_driving(&self) -> Vec<String> {
        if !self.driving {
            return vec![];
        }
        self.racers.iter().filter(|r| !self.done.contains_key(*r)).cloned().collect()
    }

    pub fn wait_left(&self, now: f64) -> Option<f64> {
        let first = self.first_finish.filter(|_| self.driving)?;
        Some((first + WAIT_S - now).max(0.0))
    }

    /// 1-based, in the order players joined; the host is 1.
    pub fn player_number(&self, id: &str) -> usize {
        self.members.iter().position(|m| m.0 == id).map_or(0, |i| i + 1)
    }

    fn broadcast(&self, msg: Msg, event: Event) -> Vec<Out> {
        vec![send(None, msg), Out::Event(event)]
    }

    fn take_accept(&mut self, id: &str) -> Vec<Out> {
        if self.offer.is_some() {
            self.accepted.insert(id.to_string());
        }
        self.check_start()
    }

    fn check_start(&mut self) -> Vec<Out> {
        if self.offer.is_none() || !self.members.iter().all(|m| self.accepted.contains(&m.0)) {
            return vec![];
        }
        let (opponent, seed) = self.offer.take().unwrap();
        self.accepted.clear();
        self.racers = self.members.iter().map(|m| m.0.clone()).collect();
        self.broadcast(Msg::Start, Event::Start { opponent, seed })
    }

    fn take_ready(&mut self, id: &str, stage: usize) -> Vec<Out> {
        if !self.racers.iter().any(|r| r == id) {
            return vec![];
        }
        if stage != self.ready_stage {
            self.ready.clear();
            self.ready_stage = stage;
        }
        self.ready.insert(id.to_string());
        self.check_go()
    }

    fn check_go(&mut self) -> Vec<Out> {
        if self.racers.is_empty() || !self.racers.iter().all(|r| self.ready.contains(r)) {
            return vec![];
        }
        let stage = self.ready_stage;
        self.ready.clear();
        self.begin_stage(stage);
        self.broadcast(Msg::Go { stage }, Event::Go { stage })
    }

    fn begin_stage(&mut self, stage: usize) {
        self.stage = stage;
        self.driving = true;
        self.done.clear();
        self.first_finish = None;
    }

    fn end_rally(&mut self) {
        self.driving = false;
        self.racers.clear();
        self.ready.clear();
        self.offer = None;
    }

    /// Host only: a player left the rally; the stage and later starts stop waiting for them.
    fn drop_racer(&mut self, id: &str, stage: usize, now: f64) -> Vec<Out> {
        let mut out = self.record(id, stage, false, false, now);
        self.racers.retain(|r| r != id);
        out.push(send(None, Msg::QuitRally { id: id.to_string(), stage }));
        out.extend(self.check_go());
        out.extend(self.settle(now));
        out
    }

    /// Host only: notes a player done with the stage and settles it once everyone is in.
    fn record(&mut self, id: &str, stage: usize, beat: bool, finished: bool, now: f64) -> Vec<Out> {
        if !self.driving || stage != self.stage || !self.racers.iter().any(|r| r == id) {
            return vec![];
        }
        self.done.insert(id.to_string(), beat);
        let id = id.to_string();
        // Tells the guests who is done, so their wait timer and still-driving list match the host's.
        let mut out = vec![if finished {
            self.first_finish.get_or_insert(now);
            send(None, Msg::Finished { id, stage, beat })
        } else {
            send(None, Msg::GaveUp { id, stage })
        }];
        out.extend(self.settle(now));
        out
    }

    fn settle(&mut self, now: f64) -> Vec<Out> {
        if !self.is_host() || !self.driving {
            return vec![];
        }
        let all_in = self.racers.iter().all(|r| self.done.contains_key(r));
        let timed_out = self.first_finish.is_some_and(|t| now >= t + WAIT_S);
        if !all_in && !timed_out {
            return vec![];
        }
        self.driving = false;
        let stage = self.stage;
        let cleared = self.done.values().any(|b| *b);
        self.broadcast(Msg::Result { stage, cleared }, Event::Result { stage, cleared })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// A host and its guests wired together in memory, with every event each side got.
    struct Room {
        lobbies: Vec<Lobby>,
        queue: VecDeque<(String, Out)>,
        events: BTreeMap<String, Vec<Event>>,
    }

    fn id(i: usize) -> String {
        if i == 0 { "h".into() } else { format!("g{i}") }
    }

    impl Room {
        fn new(levels: &[i64]) -> Room {
            let mut room = Room { lobbies: vec![Lobby::host("K7Q2", "h", levels[0])], queue: VecDeque::new(), events: BTreeMap::new() };
            for &level in &levels[1..] {
                room.add(level);
            }
            room
        }

        fn add(&mut self, level: i64) {
            let g = id(self.lobbies.len());
            self.lobbies.push(Lobby::guest("K7Q2", &g, "h", level));
            self.act("h", |l| l.joined(&g));
            self.act(&g, |l| l.joined("h"));
            self.pump(0.0);
        }

        fn lobby(&mut self, who: &str) -> &mut Lobby {
            self.lobbies.iter_mut().find(|l| l.me == who).unwrap()
        }

        fn act(&mut self, who: &str, f: impl FnOnce(&mut Lobby) -> Vec<Out>) {
            let out = f(self.lobby(who));
            self.queue.extend(out.into_iter().map(|o| (who.to_string(), o)));
        }

        fn drop_guest(&mut self, who: &str, now: f64) {
            self.lobbies.retain(|l| l.me != who);
            self.act("h", |l| l.left(who, now));
            self.pump(now);
        }

        /// Delivers every queued message: a guest only reaches the host, the host reaches whoever `to` names.
        fn pump(&mut self, now: f64) {
            while let Some((from, out)) = self.queue.pop_front() {
                match out {
                    Out::Event(e) => self.events.entry(from).or_default().push(e),
                    Out::Send { to, msg } => {
                        let targets: Vec<String> = if from != "h" {
                            vec!["h".into()]
                        } else if let Some(to) = to {
                            vec![to]
                        } else {
                            self.lobbies.iter().map(|l| l.me.clone()).filter(|m| m != "h").collect()
                        };
                        for t in targets {
                            if self.lobbies.iter().any(|l| l.me == t) {
                                let msg = msg.clone();
                                self.act(&t, |l| l.receive(&from, msg, now));
                            }
                        }
                    }
                }
            }
        }

        fn events(&self, who: &str) -> Vec<Event> {
            self.events.get(who).cloned().unwrap_or_default()
        }

        fn everyone(&self) -> Vec<String> {
            self.lobbies.iter().map(|l| l.me.clone()).collect()
        }

        fn all_got(&self, e: &Event) -> bool {
            self.everyone().iter().all(|w| self.events(w).contains(e))
        }

        /// Proposes, has everyone accept and starts stage 0.
        fn race(&mut self) {
            self.act("h", |l| l.propose("rival", 42));
            self.pump(0.0);
            for w in self.everyone() {
                self.act(&w, |l| l.accept("car"));
                self.pump(0.0);
            }
            for w in self.everyone() {
                self.act(&w, |l| l.ready(0));
                self.pump(0.0);
            }
        }
    }

    fn pose(id: &str) -> Pose {
        Pose { id: id.into(), car: "car".into(), stage: 0, t: 1.0, pos: [1.0, 2.0, 3.0], rot: [0.0, 0.0, 0.0, 1.0], speed: 5.0, steer: 0.1, ..Default::default() }
    }

    #[test]
    fn members_and_min_level_reach_everyone() {
        let mut room = Room::new(&[3, 1, 5]);
        for w in room.everyone() {
            assert_eq!(room.lobby(&w).count(), 3);
            assert_eq!(room.lobby(&w).min_level(), 1);
            assert_eq!(room.lobby(&w).player_number("h"), 1);
        }
    }

    #[test]
    fn a_fifth_player_and_an_old_version_are_refused() {
        let mut room = Room::new(&[1, 1, 1, 1]);
        room.add(1);
        assert_eq!(room.events("g4"), vec![Event::Ended("Lobby is full".into())]);
        assert_eq!(room.lobby("h").count(), 4);
        let out = room.lobby("h").receive("old", Msg::Hello { level: 1, version: PROTOCOL + 1 }, 0.0);
        assert_eq!(out, vec![send(Some("old"), Msg::Refused("Update the game to join".into()))]);
    }

    #[test]
    fn one_decline_cancels_the_rally_for_everyone() {
        let mut room = Room::new(&[1, 1, 1]);
        room.act("h", |l| l.propose("rival", 42));
        room.pump(0.0);
        assert!(room.all_got(&Event::Proposed { opponent: "rival".into(), seed: 42 }));
        room.act("h", |l| l.accept("car"));
        room.act("g1", |l| l.decline());
        room.pump(0.0);
        room.act("g2", |l| l.accept("car"));
        room.pump(0.0);
        assert!(room.all_got(&Event::Cancelled));
        assert!(room.everyone().iter().all(|w| !room.events(w).iter().any(|e| matches!(e, Event::Start { .. }))));
        assert_eq!(room.lobby("h").count(), 3);
    }

    #[test]
    fn start_waits_for_every_accept() {
        let mut room = Room::new(&[1, 1, 1]);
        room.act("h", |l| l.propose("rival", 42));
        room.pump(0.0);
        let start = Event::Start { opponent: "rival".into(), seed: 42 };
        for w in ["h", "g1"] {
            room.act(w, |l| l.accept("car"));
            room.pump(0.0);
            assert!(!room.events("h").contains(&start));
        }
        room.act("g2", |l| l.accept("car"));
        room.pump(0.0);
        assert!(room.all_got(&start));
    }

    #[test]
    fn go_waits_for_every_ready() {
        let mut room = Room::new(&[1, 1]);
        room.act("h", |l| l.propose("rival", 42));
        room.pump(0.0);
        for w in ["h", "g1"] {
            room.act(w, |l| l.accept("car"));
        }
        room.pump(0.0);
        room.act("g1", |l| l.ready(0));
        room.pump(0.0);
        assert!(!room.events("g1").contains(&Event::Go { stage: 0 }));
        room.act("h", |l| l.ready(0));
        room.pump(0.0);
        assert!(room.all_got(&Event::Go { stage: 0 }));
    }

    #[test]
    fn any_beat_clears_the_stage() {
        for (beats, cleared) in [([false, true, false], true), ([false, false, false], false)] {
            let mut room = Room::new(&[1, 1, 1]);
            room.race();
            for (w, beat) in ["h", "g1", "g2"].into_iter().zip(beats) {
                room.act(w, |l| l.finished(0, beat, 5.0));
                room.pump(5.0);
            }
            assert!(room.all_got(&Event::Result { stage: 0, cleared }));
        }
    }

    #[test]
    fn the_wait_ends_thirty_seconds_after_the_first_finish() {
        let mut room = Room::new(&[1, 1]);
        room.race();
        room.act("g1", |l| l.finished(0, true, 10.0));
        room.pump(10.0);
        room.act("h", |l| l.tick(39.9));
        room.pump(39.9);
        assert!(!room.events("h").iter().any(|e| matches!(e, Event::Result { .. })));
        room.act("h", |l| l.tick(40.0));
        room.pump(40.0);
        assert!(room.all_got(&Event::Result { stage: 0, cleared: true }));
    }

    #[test]
    fn a_dropped_guest_counts_as_gave_up() {
        let mut room = Room::new(&[1, 1, 1]);
        room.race();
        room.act("h", |l| l.finished(0, false, 5.0));
        room.act("g1", |l| l.finished(0, true, 5.0));
        room.pump(5.0);
        room.drop_guest("g2", 6.0);
        assert!(room.all_got(&Event::Result { stage: 0, cleared: true }));
        assert_eq!(room.lobby("g1").count(), 2);
    }

    #[test]
    fn a_guest_who_quits_the_rally_holds_nothing_up_and_stays_in_the_lobby() {
        let mut room = Room::new(&[1, 1, 1]);
        room.race();
        room.act("g2", |l| l.quit_rally(0));
        room.act("h", |l| l.finished(0, true, 2.0));
        room.act("g1", |l| l.finished(0, false, 2.0));
        room.pump(2.0);
        assert!(room.events("h").contains(&Event::Result { stage: 0, cleared: true }));
        room.act("h", |l| l.ready(1));
        room.act("g1", |l| l.ready(1));
        room.pump(3.0);
        assert!(room.events("g1").contains(&Event::Go { stage: 1 }));
        assert_eq!(room.lobby("h").count(), 3);
        assert!(!room.lobby("g1").still_driving().contains(&"g2".to_string()));
    }

    #[test]
    fn the_host_leaving_ends_the_lobby() {
        let mut room = Room::new(&[1, 1, 1]);
        room.act("h", |l| l.leave());
        room.pump(0.0);
        assert_eq!(room.events("g1"), vec![Event::Ended("The host left".into())]);
        assert_eq!(room.events("g2"), vec![Event::Ended("The host left".into())]);
        assert_eq!(room.lobby("g1").left("h", 0.0), vec![Out::Event(Event::Ended("The host left".into()))]);
    }

    #[test]
    fn guest_poses_are_relayed_to_the_other_guests() {
        let mut room = Room::new(&[1, 1, 1]);
        room.race();
        room.act("g1", |_| vec![send(None, Msg::Pose(pose("g1")))]);
        room.pump(1.0);
        for w in ["h", "g2"] {
            assert_eq!(room.lobby(w).poses(), vec![&pose("g1")]);
        }
        assert!(room.lobby("g1").poses().is_empty());
    }

    #[test]
    fn still_driving_lists_who_has_not_finished() {
        let mut room = Room::new(&[1, 1, 1]);
        room.race();
        assert_eq!(room.lobby("h").still_driving(), vec!["h", "g1", "g2"]);
        room.act("g1", |l| l.finished(0, false, 5.0));
        room.act("h", |l| l.gave_up(0, 5.0));
        room.pump(5.0);
        assert_eq!(room.lobby("h").still_driving(), vec!["g2"]);
    }

    #[test]
    fn still_driving_is_exact_on_guests_too() {
        let mut room = Room::new(&[1, 1, 1]);
        room.race();
        room.act("g1", |l| l.finished(0, false, 5.0));
        room.act("h", |l| l.gave_up(0, 5.0));
        room.pump(5.0);
        for w in ["h", "g1", "g2"] {
            assert_eq!(room.lobby(w).still_driving(), vec!["g2"]);
        }
    }

    #[test]
    fn wait_left_counts_down_from_the_first_finish() {
        let mut room = Room::new(&[1, 1, 1]);
        room.race();
        assert_eq!(room.lobby("h").wait_left(5.0), None);
        room.act("g1", |l| l.finished(0, true, 10.0));
        room.pump(10.0);
        for w in ["h", "g1", "g2"] {
            assert_eq!(room.lobby(w).wait_left(17.0), Some(23.0));
        }
        assert_eq!(room.lobby("h").wait_left(50.0), Some(0.0));
    }
}
