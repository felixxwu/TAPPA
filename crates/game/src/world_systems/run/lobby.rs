//! A multiplayer lobby's shared state: who is in it, the rally they race, and when each stage starts and ends.

use super::Reason;
use super::trace::Trace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const PROTOCOL: u32 = 6;
pub const MAX_PLAYERS: usize = 8;
pub const MAX_LOCAL_PLAYERS: usize = 4;
pub const WAIT_S: f64 = 30.0;
const WRECK_NOTICE_S: f64 = 3.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Standing {
    pub id: String,
    pub time: Option<f64>,
    #[serde(default)]
    pub out: Option<Reason>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Msg {
    Hello {
        version: u32,
        #[serde(default)]
        bake: String,
    },
    Members(Vec<String>),
    Refused(String),
    Propose { opponent: String, seed: u64 },
    Accept { car: String },
    Decline,
    Start,
    Ready { stage: usize },
    Go { stage: usize },
    Pose(Pose),
    Dents(CarDents),
    Finished { id: String, stage: usize, beat: bool, time: f64 },
    GaveUp { id: String, stage: usize },
    Wrecked { id: String, stage: usize },
    Result { stage: usize, cleared: bool, standings: Vec<Standing> },
    Draft { stage: usize, cards: Vec<String> },
    Picked { stage: usize, pi: f64 },
    AveragePi { stage: usize, pi: f64 },
    Retry,
    Over,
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
    #[serde(default)]
    pub rpm: f32,
    #[serde(default)]
    pub redline: f32,
    #[serde(default)]
    pub throttle: f32,
    #[serde(default)]
    pub gear: i32,
    #[serde(default)]
    pub hp: f32,
    #[serde(default)]
    pub brake: f32,
    #[serde(default)]
    pub misfires: i64,
    #[serde(default)]
    pub limiter_cuts: i64,
    #[serde(default)]
    pub nitrous: bool,
    #[serde(default)]
    pub engine_from: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along_m: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CarDents {
    pub id: String,
    pub bounds: [[f32; 3]; 2],
    pub cm: Vec<i8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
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
    Draft { stage: usize },
    AveragePi { stage: usize, pi: f64 },
    Retry,
    Over,
    Ended(String),
}

#[derive(Clone, Debug, Default)]
pub struct Lobby {
    code: String,
    me: String,
    host: String,
    bake: String,
    members: Vec<String>,
    poses: BTreeMap<String, Pose>,
    step: Step,
}

#[derive(Clone, Debug, Default)]
enum Step {
    #[default]
    Idle,
    Inviting(Invite),
    Racing(Box<Rally>),
}

#[derive(Clone, Debug)]
struct Invite {
    opponent: String,
    seed: u64,
    accepted: BTreeSet<String>,
    declined: bool,
}

#[derive(Clone, Debug, Default)]
struct Rally {
    racers: Vec<String>,
    ready: BTreeSet<String>,
    ready_stage: usize,
    picks: BTreeMap<String, f64>,
    picks_stage: usize,
    draft: Option<(usize, Vec<String>)>,
    draft_wait: Option<usize>,
    stage: Option<Stage>,
}

#[derive(Clone, Debug)]
struct Stage {
    number: usize,
    traces: BTreeMap<String, Trace>,
    clock_s: f64,
    notice: Option<(String, f64)>,
    play: Play,
}

#[derive(Clone, Debug)]
enum Play {
    Driving(Drive),
    Over(Vec<Standing>),
}

#[derive(Clone, Debug, Default)]
struct Drive {
    went_at: Option<f64>,
    first_finish: Option<f64>,
    results: BTreeMap<String, Finish>,
}

#[derive(Clone, Copy, Debug)]
struct Finish {
    beat: bool,
    time: Result<f64, Reason>,
}

impl Rally {
    fn has(&self, id: &str) -> bool {
        self.racers.iter().any(|r| r == id)
    }

    fn lose(&mut self, id: &str) {
        self.racers.retain(|r| r != id);
        self.ready.remove(id);
        self.picks.remove(id);
    }

    fn mark_ready(&mut self, id: &str, stage: usize) {
        if stage != self.ready_stage {
            self.ready.clear();
            self.ready_stage = stage;
        }
        self.ready.insert(id.to_string());
    }

    fn is_ready(&self, id: &str, stage: usize) -> bool {
        stage == self.ready_stage && self.ready.contains(id)
    }

    fn drive(&self) -> Option<(&Stage, &Drive)> {
        let stage = self.stage.as_ref()?;
        match &stage.play {
            Play::Driving(d) => Some((stage, d)),
            Play::Over(_) => None,
        }
    }
}

fn short_key(key: &str) -> &str {
    key.get(..8).unwrap_or(key)
}

fn send(to: Option<&str>, msg: Msg) -> Out {
    Out::Send { to: to.map(str::to_string), msg }
}

impl Lobby {
    pub fn host(code: &str, me: &str) -> Lobby {
        Lobby::guest(code, me, me)
    }

    pub fn guest(code: &str, me: &str, host: &str) -> Lobby {
        Lobby {
            code: code.to_string(),
            me: me.to_string(),
            host: host.to_string(),
            members: vec![me.to_string()],
            ..Lobby::default()
        }
    }

    pub fn set_bake(&mut self, key: &str) {
        self.bake = key.to_string();
    }

    pub fn is_host(&self) -> bool {
        self.me == self.host
    }

    pub fn count(&self) -> usize {
        self.members.len()
    }

    pub fn members(&self) -> &[String] {
        &self.members
    }

    pub fn others(&self) -> Vec<String> {
        self.members.iter().filter(|m| **m != self.me).cloned().collect()
    }

    pub fn newly_ready(&self, from: &str, msg: &Msg) -> bool {
        let Msg::Ready { stage } = msg else { return false };
        self.is_host() && from != self.me && self.rally().is_some_and(|r| r.has(from) && !r.is_ready(from, *stage))
    }

    pub fn pressed_ready(&self, stage: usize) -> bool {
        self.rally().is_some_and(|r| r.is_ready(&self.me, stage))
    }

    pub fn invite(&self) -> Option<&str> {
        match &self.step {
            Step::Inviting(i) if !i.declined => Some(&i.opponent),
            _ => None,
        }
    }

    fn rally(&self) -> Option<&Rally> {
        match &self.step {
            Step::Racing(r) => Some(r),
            _ => None,
        }
    }

    fn rally_mut(&mut self) -> Option<&mut Rally> {
        match &mut self.step {
            Step::Racing(r) => Some(r),
            _ => None,
        }
    }

    fn stage(&self) -> Option<&Stage> {
        self.rally()?.stage.as_ref()
    }

    fn stage_mut(&mut self) -> Option<&mut Stage> {
        self.rally_mut()?.stage.as_mut()
    }

    fn drives(&self, id: &str, stage: usize) -> bool {
        self.rally().is_some_and(|r| r.has(id) && r.drive().is_some_and(|(s, _)| s.number == stage))
    }

    fn stop_driving(&mut self, standings: Vec<Standing>) {
        if let Some(s) = self.stage_mut() {
            s.play = Play::Over(standings);
        }
    }

    fn start_rally(&mut self) {
        self.step = Step::Racing(Box::new(Rally { racers: self.members.clone(), ..Rally::default() }));
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn me(&self) -> &str {
        &self.me
    }

    pub fn joined(&mut self, peer: &str) -> Vec<Out> {
        if !self.is_host() && peer == self.host {
            return vec![send(Some(peer), Msg::Hello { version: PROTOCOL, bake: self.bake.clone() })];
        }
        vec![]
    }

    pub fn left(&mut self, peer: &str, now: f64) -> Vec<Out> {
        if !self.is_host() {
            return if peer == self.host { vec![Out::Event(Event::Ended("The host left".into()))] } else { vec![] };
        }
        if !self.members.iter().any(|m| *m == peer) {
            return vec![];
        }
        let stage = self.stage().map_or(0, |s| s.number);
        let mut out = self.record(peer, stage, false, Err(Reason::Quit), now);
        self.members.retain(|m| *m != peer);
        match &mut self.step {
            Step::Idle => {}
            Step::Inviting(i) => {
                i.accepted.remove(peer);
            }
            Step::Racing(r) => r.lose(peer),
        }
        self.poses.remove(peer);
        out.push(send(None, Msg::Members(self.members.clone())));
        out.extend(self.check_start());
        out.extend(self.check_picks());
        out.extend(self.check_go());
        out.extend(self.settle(now));
        out
    }

    pub fn takes_car_update(&self, from: &str, id: &str) -> bool {
        id != self.me && (from == id || from == self.host) && self.player_number(id) > 0
    }

    pub fn receive(&mut self, from: &str, msg: Msg, now: f64) -> Vec<Out> {
        self.keep_clock(now);
        if let Msg::Pose(Pose { id, .. }) | Msg::Dents(CarDents { id, .. }) = &msg {
            if !self.takes_car_update(from, id) {
                return vec![];
            }
        }
        if let Msg::Pose(Pose { id, stage, t, along_m: Some(m), .. }) = &msg {
            let latest = self.latest_clock_s();
            if let Some(s) = self.stage_mut().filter(|s| s.number == *stage && *t <= latest) {
                s.traces.entry(id.clone()).or_default().add(*t, *m as f64);
            }
        }
        if self.is_host() {
            self.host_receive(from, msg, now)
        } else {
            self.guest_receive(msg, now)
        }
    }

    fn host_receive(&mut self, from: &str, msg: Msg, now: f64) -> Vec<Out> {
        match msg {
            Msg::Hello { version, bake } => {
                if version != PROTOCOL {
                    return vec![send(Some(from), Msg::Refused("Update the game to join".into()))];
                }
                if bake != self.bake {
                    return vec![send(Some(from), Msg::Refused(format!("Different map data (yours {}, host {})", short_key(&bake), short_key(&self.bake))))];
                }
                if self.members.iter().any(|m| *m == from) {
                    return vec![send(None, Msg::Members(self.members.clone()))];
                }
                if self.members.len() >= MAX_PLAYERS {
                    return vec![send(Some(from), Msg::Refused("Lobby is full".into()))];
                }
                self.members.push(from.to_string());
                let invite = match &self.step {
                    Step::Inviting(i) => Some(send(Some(from), Msg::Propose { opponent: i.opponent.clone(), seed: i.seed })),
                    _ => None,
                };
                std::iter::once(send(None, Msg::Members(self.members.clone()))).chain(invite).collect()
            }
            Msg::Accept { .. } => self.take_accept(from),
            Msg::Decline => self.decline(),
            Msg::Ready { stage } => self.take_ready(from, stage),
            Msg::Picked { stage, pi } => self.take_pick(from, stage, pi),
            Msg::Finished { stage, beat, time, .. } => self.record(from, stage, beat, Ok(time), now),
            Msg::GaveUp { stage, .. } => self.record(from, stage, false, Err(Reason::Quit), now),
            Msg::Wrecked { stage, .. } => {
                if !self.drives(from, stage) {
                    return vec![];
                }
                let id = from.to_string();
                self.note_wreck(&id, now);
                let mut out = vec![send(None, Msg::Wrecked { id: id.clone(), stage })];
                out.extend(self.record(&id, stage, false, Err(Reason::Wrecked), now));
                out
            }
            Msg::Pose(pose) => {
                let out = self
                    .members
                    .iter()
                    .filter(|m| **m != self.me && **m != from)
                    .map(|m| send(Some(m), Msg::Pose(pose.clone())))
                    .collect();
                self.poses.insert(pose.id.clone(), pose);
                out
            }
            Msg::Dents(dents) => {
                self.members.iter().filter(|m| **m != self.me && **m != from).map(|m| send(Some(m), Msg::Dents(dents.clone()))).collect()
            }
            Msg::QuitRally { stage, .. } => self.drop_racer(from, stage, now),
            Msg::Leave => self.left(from, now),
            _ => vec![],
        }
    }

    fn guest_receive(&mut self, msg: Msg, now: f64) -> Vec<Out> {
        let event = match msg {
            Msg::Members(members) => {
                self.poses.retain(|id, _| members.contains(id));
                if let Some(r) = self.rally_mut() {
                    r.racers.retain(|id| members.contains(id));
                }
                self.members = members;
                return vec![];
            }
            Msg::Refused(reason) => Event::Ended(reason),
            Msg::Propose { opponent, seed } => {
                self.open_invite(&opponent, seed);
                Event::Proposed { opponent, seed }
            }
            Msg::Decline => {
                if matches!(self.step, Step::Inviting(_)) {
                    self.step = Step::Idle;
                }
                Event::Cancelled
            }
            Msg::Start => {
                let Step::Inviting(Invite { opponent, seed, .. }) = &self.step else { return vec![] };
                let (opponent, seed) = (opponent.clone(), *seed);
                self.start_rally();
                Event::Start { opponent, seed }
            }
            Msg::Go { stage } => {
                self.begin_stage(stage);
                Event::Go { stage }
            }
            Msg::Finished { id, stage, beat, time } => {
                self.mark_done(&id, stage, beat, Ok(time), now);
                return vec![];
            }
            Msg::GaveUp { id, stage } => {
                self.mark_done(&id, stage, false, Err(Reason::Quit), now);
                return vec![];
            }
            Msg::Wrecked { id, stage } => {
                if id != self.me && self.rally().and_then(Rally::drive).is_some_and(|(s, _)| s.number == stage) {
                    self.note_wreck(&id, now);
                    self.mark_done(&id, stage, false, Err(Reason::Wrecked), now);
                }
                return vec![];
            }
            Msg::Result { stage, cleared, standings } => {
                self.stop_driving(standings);
                Event::Result { stage, cleared }
            }
            Msg::Draft { stage, cards } => {
                let Some(r) = self.rally_mut() else { return vec![] };
                r.draft = Some((stage, cards));
                if r.draft_wait != Some(stage) {
                    return vec![];
                }
                r.draft_wait = None;
                return vec![Out::Event(Event::Draft { stage })];
            }
            Msg::AveragePi { stage, pi } => Event::AveragePi { stage, pi },
            Msg::Retry => {
                self.stop_driving(vec![]);
                Event::Retry
            }
            Msg::Over => {
                self.step = Step::Idle;
                Event::Over
            }
            Msg::Pose(pose) => {
                self.poses.insert(pose.id.clone(), pose);
                return vec![];
            }
            Msg::QuitRally { id, .. } => {
                if let Some(r) = self.rally_mut() {
                    r.racers.retain(|r| *r != id);
                }
                return vec![];
            }
            Msg::Leave => Event::Ended("The host left".into()),
            _ => return vec![],
        };
        vec![Out::Event(event)]
    }

    pub fn latest_clock_s(&self) -> f64 {
        self.stage().map_or(0.0, |s| s.clock_s) + WAIT_S
    }

    fn keep_clock(&mut self, now: f64) {
        if let Some(Stage { clock_s, play: Play::Driving(d), .. }) = self.stage_mut() {
            *clock_s = now - *d.went_at.get_or_insert(now);
        }
    }

    fn note_wreck(&mut self, id: &str, now: f64) {
        if id == self.me {
            return;
        }
        if let Some(s) = self.stage_mut() {
            s.notice = Some((id.to_string(), now));
        }
    }

    fn open_invite(&mut self, opponent: &str, seed: u64) {
        self.step = Step::Inviting(Invite { opponent: opponent.to_string(), seed, accepted: BTreeSet::new(), declined: false });
    }

    pub fn tick(&mut self, now: f64) -> Vec<Out> {
        self.keep_clock(now);
        self.settle(now)
    }

    pub fn propose(&mut self, opponent: &str, seed: u64) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        self.open_invite(opponent, seed);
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
            if let Step::Inviting(i) = &mut self.step {
                i.declined = true;
            }
            return vec![send(Some(&self.host), Msg::Decline)];
        }
        if !matches!(self.step, Step::Inviting(_)) {
            return vec![];
        }
        self.step = Step::Idle;
        self.broadcast(Msg::Decline, Event::Cancelled)
    }

    pub fn ready(&mut self, stage: usize) -> Vec<Out> {
        let me = self.me.clone();
        if !self.is_host() {
            if let Some(r) = self.rally_mut() {
                r.mark_ready(&me, stage);
            }
            return vec![send(Some(&self.host), Msg::Ready { stage })];
        }
        self.take_ready(&me, stage)
    }

    pub fn picked(&mut self, stage: usize, pi: f64) -> Vec<Out> {
        if !self.is_host() {
            return vec![send(Some(&self.host), Msg::Picked { stage, pi })];
        }
        let me = self.me.clone();
        self.take_pick(&me, stage, pi)
    }

    pub fn finished(&mut self, stage: usize, beat: bool, time: f64, now: f64) -> Vec<Out> {
        let me = self.me.clone();
        if self.is_host() {
            return self.record(&me, stage, beat, Ok(time), now);
        }
        self.mark_done(&me, stage, beat, Ok(time), now);
        vec![send(Some(&self.host), Msg::Finished { id: self.me.clone(), stage, beat, time })]
    }

    pub fn gave_up(&mut self, stage: usize, now: f64) -> Vec<Out> {
        let me = self.me.clone();
        if self.is_host() {
            return self.record(&me, stage, false, Err(Reason::Quit), now);
        }
        self.mark_done(&me, stage, false, Err(Reason::Quit), now);
        vec![send(Some(&self.host), Msg::GaveUp { id: self.me.clone(), stage })]
    }

    pub fn wrecked(&mut self, stage: usize, now: f64) -> Vec<Out> {
        let me = self.me.clone();
        if self.is_host() {
            if !self.drives(&me, stage) {
                return vec![];
            }
            let mut out = vec![send(None, Msg::Wrecked { id: me.clone(), stage })];
            out.extend(self.record(&me, stage, false, Err(Reason::Wrecked), now));
            return out;
        }
        self.mark_done(&me, stage, false, Err(Reason::Wrecked), now);
        vec![send(Some(&self.host), Msg::Wrecked { id: me, stage })]
    }

    pub fn wreck_notice(&self, now: f64) -> Option<String> {
        let (id, at) = self.stage()?.notice.as_ref()?;
        if now >= at + WRECK_NOTICE_S {
            return None;
        }
        let n = self.player_number(id);
        (n > 0).then(|| format!("Player {n} wrecked"))
    }

    pub fn retry(&mut self) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        self.stop_driving(vec![]);
        self.broadcast(Msg::Retry, Event::Retry)
    }

    pub fn over(&mut self) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        self.step = Step::Idle;
        self.broadcast(Msg::Over, Event::Over)
    }

    pub fn leave(&mut self) -> Vec<Out> {
        vec![send(if self.is_host() { None } else { Some(&self.host) }, Msg::Leave)]
    }

    pub fn poses(&self) -> Vec<&Pose> {
        self.poses.values().collect()
    }

    pub fn traces(&self) -> impl Iterator<Item = (&str, &Trace)> {
        self.stage().into_iter().flat_map(|s| &s.traces).map(|(id, t)| (id.as_str(), t))
    }

    pub fn standings(&self) -> &[Standing] {
        match self.stage() {
            Some(Stage { play: Play::Over(standings), .. }) => standings,
            _ => &[],
        }
    }

    pub fn send_draft(&mut self, stage: usize, cards: Vec<String>) -> Vec<Out> {
        if !self.is_host() {
            return vec![];
        }
        if let Some(r) = self.rally_mut() {
            r.draft = Some((stage, cards.clone()));
        }
        vec![send(None, Msg::Draft { stage, cards })]
    }

    pub fn draft_cards(&self, stage: usize) -> Option<Vec<String>> {
        self.rally()?.draft.as_ref().filter(|(s, _)| *s == stage).map(|(_, c)| c.clone())
    }

    pub fn await_draft(&mut self, stage: usize) -> Vec<Out> {
        if !self.is_host() {
            if let Some(r) = self.rally_mut() {
                r.draft_wait = Some(stage);
            }
        }
        vec![]
    }

    pub fn still_driving(&self) -> Vec<String> {
        let Some((rally, (_, drive))) = self.rally().and_then(|r| Some((r, r.drive()?))) else { return vec![] };
        rally.racers.iter().filter(|r| !drive.results.contains_key(*r)).cloned().collect()
    }

    pub fn wait_left(&self, now: f64) -> Option<f64> {
        let first = self.rally()?.drive()?.1.first_finish?;
        Some((first + WAIT_S - now).max(0.0))
    }

    pub fn player_number(&self, id: &str) -> usize {
        self.members.iter().position(|m| m == id).map_or(0, |i| i + 1)
    }

    fn broadcast(&self, msg: Msg, event: Event) -> Vec<Out> {
        vec![send(None, msg), Out::Event(event)]
    }

    fn take_accept(&mut self, id: &str) -> Vec<Out> {
        if let Step::Inviting(i) = &mut self.step {
            i.accepted.insert(id.to_string());
        }
        self.check_start()
    }

    fn check_start(&mut self) -> Vec<Out> {
        let Step::Inviting(Invite { opponent, seed, accepted, .. }) = &self.step else { return vec![] };
        if !self.members.iter().all(|m| accepted.contains(m)) {
            return vec![];
        }
        let (opponent, seed) = (opponent.clone(), *seed);
        self.start_rally();
        self.broadcast(Msg::Start, Event::Start { opponent, seed })
    }

    fn take_ready(&mut self, id: &str, stage: usize) -> Vec<Out> {
        let Some(r) = self.rally_mut().filter(|r| r.has(id)) else { return vec![] };
        r.mark_ready(id, stage);
        self.check_go()
    }

    fn check_go(&mut self) -> Vec<Out> {
        let Some(r) = self.rally().filter(|r| !r.racers.is_empty() && r.racers.iter().all(|id| r.ready.contains(id))) else { return vec![] };
        let stage = r.ready_stage;
        self.begin_stage(stage);
        self.broadcast(Msg::Go { stage }, Event::Go { stage })
    }

    fn take_pick(&mut self, id: &str, stage: usize, pi: f64) -> Vec<Out> {
        let Some(r) = self.rally_mut().filter(|r| pi.is_finite() && r.has(id)) else { return vec![] };
        if stage != r.picks_stage {
            r.picks.clear();
            r.picks_stage = stage;
        }
        r.picks.insert(id.to_string(), pi);
        self.check_picks()
    }

    fn check_picks(&mut self) -> Vec<Out> {
        let Some(r) = self.rally_mut().filter(|r| !r.racers.is_empty() && r.racers.iter().all(|id| r.picks.contains_key(id))) else { return vec![] };
        let (stage, pi) = (r.picks_stage, r.picks.values().sum::<f64>() / r.picks.len() as f64);
        r.picks.clear();
        self.broadcast(Msg::AveragePi { stage, pi }, Event::AveragePi { stage, pi })
    }

    fn begin_stage(&mut self, number: usize) {
        let Some(r) = self.rally_mut() else { return };
        r.ready.clear();
        r.draft = None;
        r.draft_wait = None;
        r.stage = Some(Stage { number, traces: BTreeMap::new(), clock_s: 0.0, notice: None, play: Play::Driving(Drive::default()) });
    }

    fn drop_racer(&mut self, id: &str, stage: usize, now: f64) -> Vec<Out> {
        let mut out = self.record(id, stage, false, Err(Reason::Quit), now);
        if let Some(r) = self.rally_mut() {
            r.lose(id);
        }
        out.push(send(None, Msg::QuitRally { id: id.to_string(), stage }));
        out.extend(self.check_picks());
        out.extend(self.check_go());
        out.extend(self.settle(now));
        out
    }

    fn mark_done(&mut self, id: &str, stage: usize, beat: bool, time: Result<f64, Reason>, now: f64) {
        let Some(Stage { traces, play: Play::Driving(drive), .. }) = self.stage_mut().filter(|s| s.number == stage) else { return };
        drive.results.insert(id.to_string(), Finish { beat, time });
        if let Ok(time) = time {
            drive.first_finish.get_or_insert(now);
            traces.entry(id.to_string()).or_default().finish(time);
        }
    }

    fn record(&mut self, id: &str, stage: usize, beat: bool, time: Result<f64, Reason>, now: f64) -> Vec<Out> {
        if !self.drives(id, stage) || !self.still_driving().iter().any(|r| r == id) {
            return vec![];
        }
        self.mark_done(id, stage, beat, time, now);
        let id = id.to_string();
        let mut out = vec![match time {
            Ok(time) => send(None, Msg::Finished { id, stage, beat, time }),
            Err(_) => send(None, Msg::GaveUp { id, stage }),
        }];
        out.extend(self.settle(now));
        out
    }

    fn settle(&mut self, now: f64) -> Vec<Out> {
        let Some((rally, (stage, drive))) = self.rally().filter(|_| self.is_host()).and_then(|r| Some((r, r.drive()?))) else { return vec![] };
        let results = &drive.results;
        let all_in = rally.racers.iter().all(|r| results.contains_key(r));
        let timed_out = drive.first_finish.is_some_and(|t| now >= t + WAIT_S);
        if !all_in && !timed_out {
            return vec![];
        }
        let stage = stage.number;
        let cleared = results.values().any(|r| r.beat);
        let mut standings: Vec<Standing> = rally
            .racers
            .iter()
            .chain(results.keys().filter(|id| !rally.has(id)))
            .map(|id| {
                let result = results.get(id).map_or(Err(Reason::OutOfTime), |r| r.time);
                Standing { id: id.clone(), time: result.ok(), out: result.err() }
            })
            .collect();
        standings.sort_by(|a, b| match (a.time, b.time) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        self.stop_driving(standings.clone());
        self.broadcast(Msg::Result { stage, cleared, standings }, Event::Result { stage, cleared })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct Room {
        lobbies: Vec<Lobby>,
        queue: VecDeque<(String, Out)>,
        events: BTreeMap<String, Vec<Event>>,
    }

    fn id(i: usize) -> String {
        if i == 0 { "h".into() } else { format!("g{i}") }
    }

    impl Room {
        fn new(players: usize) -> Room {
            let mut room = Room { lobbies: vec![Lobby::host("K7Q2", "h")], queue: VecDeque::new(), events: BTreeMap::new() };
            for _ in 1..players {
                room.add();
            }
            room
        }

        fn add(&mut self) {
            let g = id(self.lobbies.len());
            self.lobbies.push(Lobby::guest("K7Q2", &g, "h"));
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
    fn a_new_rally_starts_without_anything_pressed_in_the_one_before() {
        let mut room = Room::new(2);
        let accept_all = |room: &mut Room| {
            room.act("h", |l| l.propose("rival", 42));
            room.pump(0.0);
            for w in room.everyone() {
                room.act(&w, |l| l.accept("car"));
                room.pump(0.0);
            }
        };
        accept_all(&mut room);
        room.act("h", |l| l.ready(0));
        room.act("h", |l| l.picked(0, 300.0));
        room.pump(0.0);
        assert!(room.lobby("h").pressed_ready(0));
        accept_all(&mut room);
        assert!(!room.lobby("h").pressed_ready(0));
        room.act("g1", |l| l.ready(0));
        room.act("g1", |l| l.picked(0, 300.0));
        room.pump(0.0);
        let went = |e: &Event| matches!(e, Event::Go { .. } | Event::AveragePi { .. });
        assert!(!room.events("h").iter().any(went), "the host's press from the first rally counted in the second");
    }

    #[test]
    fn a_guest_who_turns_an_invite_down_stops_seeing_it_but_still_starts_if_the_host_already_had() {
        let mut room = Room::new(2);
        room.act("h", |l| l.propose("rival", 42));
        room.pump(0.0);
        assert_eq!(room.lobby("g1").invite(), Some("rival"));
        let g = room.lobby("g1");
        g.decline();
        assert_eq!(g.invite(), None);
        assert_eq!(g.receive("h", Msg::Start, 0.0), vec![Out::Event(Event::Start { opponent: "rival".into(), seed: 42 })]);
    }

    #[test]
    fn older_poses_without_effect_signals_read_as_off() {
        let p: Pose = serde_json::from_str(r#"{"id":"a","car":"c","stage":0,"t":0.0,"pos":[0,0,0],"rot":[0,0,0,1],"speed":0.0,"steer":0.0}"#).unwrap();
        assert_eq!((p.brake, p.misfires, p.limiter_cuts, p.nitrous), (0.0, 0, 0, false));
    }

    #[test]
    fn a_pose_without_a_distance_and_one_with_unknown_fields_both_read() {
        let old = r#"{"id":"a","car":"c","stage":0,"t":1.0,"pos":[0,0,0],"rot":[0,0,0,1],"speed":1.0,"steer":0.0}"#;
        assert_eq!(serde_json::from_str::<Pose>(old).unwrap().along_m, None);
        let newer = old.replace("\"t\"", "\"not_known_yet\":7,\"t\"");
        assert_eq!(serde_json::from_str::<Pose>(&newer).unwrap(), serde_json::from_str::<Pose>(old).unwrap());
        assert!(!serde_json::to_string(&Pose::default()).unwrap().contains("along_m"));
        let sent = Pose { along_m: Some(12.0), ..pose("a") };
        assert_eq!(serde_json::from_str::<Pose>(&serde_json::to_string(&sent).unwrap()).unwrap(), sent);
    }

    fn at(id: &str, stage: usize, t: f64) -> Msg {
        Msg::Pose(Pose { stage, t, along_m: Some(t as f32 * 10.0), ..pose(id) })
    }

    fn traced(l: &Lobby, id: &str) -> Vec<[f64; 2]> {
        l.traces().find(|(i, _)| *i == id).map_or(vec![], |(_, t)| t.over(100.0))
    }

    #[test]
    fn the_other_players_distances_survive_lost_reordered_and_stale_messages() {
        let mut room = Room::new(3);
        room.race();
        for (stage, t) in [(0, 0.0), (0, 1.5), (0, 1.0), (1, 2.0), (0, 4.0)] {
            room.act("g1", |_| vec![send(None, at("g1", stage, t))]);
            room.pump(t);
        }
        let want = [[0.0, 0.0], [1.0, 10.0], [1.5, 15.0], [4.0, 40.0]];
        for who in ["h", "g2"] {
            assert_eq!(traced(room.lobby(who), "g1"), want, "{who}");
        }
        assert!(traced(room.lobby("g1"), "g1").is_empty(), "your own line comes from your own run");
    }

    #[test]
    fn a_pose_from_later_than_the_stage_has_run_is_left_out_but_a_slow_player_is_not() {
        let mut room = Room::new(2);
        room.race();
        room.act("h", |l| l.tick(100.0));
        for (now, t) in [(100.5, 1e12), (101.0, 1.0), (700.0, 597.0)] {
            room.act("g1", |_| vec![send(None, Msg::Pose(Pose { t, along_m: Some(5.0), ..pose("g1") }))]);
            room.pump(now);
        }
        assert_eq!(traced(room.lobby("h"), "g1"), [[1.0, 5.0], [597.0, 5.0]]);
    }

    #[test]
    fn a_finisher_ends_at_their_official_time_and_a_wreck_or_a_leaver_keeps_their_line() {
        let mut room = Room::new(4);
        room.race();
        for who in ["g1", "g2", "g3"] {
            room.act(who, |_| vec![send(None, at(who, 0, 1.0)), send(None, at(who, 0, 2.0))]);
        }
        room.pump(2.0);
        room.act("g1", |l| l.finished(0, true, 2.7, 2.7));
        room.act("g2", |l| l.wrecked(0, 2.7));
        room.pump(2.7);
        room.drop_guest("g3", 2.8);
        assert_eq!(traced(room.lobby("h"), "g1"), [[1.0, 10.0], [2.0, 20.0], [2.7, 100.0]]);
        assert_eq!(traced(room.lobby("g2"), "g1"), [[1.0, 10.0], [2.0, 20.0], [2.7, 100.0]]);
        for gone in ["g2", "g3"] {
            assert_eq!(traced(room.lobby("h"), gone), [[1.0, 10.0], [2.0, 20.0]], "{gone}");
        }
    }

    #[test]
    fn a_stage_started_again_forgets_the_lines_of_the_last_try() {
        let mut room = Room::new(2);
        room.race();
        room.act("g1", |_| vec![send(None, at("g1", 0, 1.0))]);
        room.pump(1.0);
        assert!(!traced(room.lobby("h"), "g1").is_empty());
        room.lobby("h").begin_stage(0);
        assert!(traced(room.lobby("h"), "g1").is_empty());
    }

    #[test]
    fn members_reach_everyone() {
        let mut room = Room::new(3);
        for w in room.everyone() {
            assert_eq!(room.lobby(&w).count(), 3);
            assert_eq!(room.lobby(&w).player_number("h"), 1);
        }
    }

    #[test]
    fn eight_players_fit_and_a_ninth_and_an_old_version_are_refused() {
        let mut room = Room::new(MAX_PLAYERS);
        assert_eq!(room.lobby("h").count(), MAX_PLAYERS);
        room.add();
        assert_eq!(room.events(&format!("g{MAX_PLAYERS}")), vec![Event::Ended("Lobby is full".into())]);
        assert_eq!(room.lobby("h").count(), MAX_PLAYERS);
        assert_eq!(room.lobby("h").player_number(&format!("g{}", MAX_PLAYERS - 1)), MAX_PLAYERS);
        let out = room.lobby("h").receive("old", Msg::Hello { version: PROTOCOL + 1, bake: String::new() }, 0.0);
        assert_eq!(out, vec![send(Some("old"), Msg::Refused("Update the game to join".into()))]);
    }

    #[test]
    fn one_decline_cancels_the_rally_for_everyone() {
        let mut room = Room::new(3);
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
        let mut room = Room::new(3);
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
    fn a_player_who_joins_while_cars_are_being_picked_is_invited_too() {
        let mut room = Room::new(2);
        room.act("h", |l| l.propose("rival", 42));
        room.act("h", |l| l.accept("car"));
        room.pump(0.0);
        room.add();
        assert_eq!(room.events("g2"), vec![Event::Proposed { opponent: "rival".into(), seed: 42 }]);
        assert_eq!(room.events("g1").len(), 1, "players already asked are not asked again");
        for w in ["g1", "g2"] {
            room.act(w, |l| l.accept("car"));
            room.pump(0.0);
        }
        assert!(room.all_got(&Event::Start { opponent: "rival".into(), seed: 42 }));
    }

    #[test]
    fn everyone_gets_the_average_pi_once_all_have_picked() {
        let mut room = Room::new(3);
        room.race();
        let averages = |room: &Room, who: &str| room.events(who).into_iter().filter(|e| matches!(e, Event::AveragePi { .. })).collect::<Vec<_>>();
        room.act("g1", |l| l.picked(1, 300.0));
        room.act("h", |l| l.picked(1, 100.0));
        room.pump(0.0);
        assert!(averages(&room, "h").is_empty(), "one player is still picking");
        room.act("g2", |l| l.picked(1, 500.0));
        room.pump(0.0);
        for who in room.everyone() {
            assert_eq!(averages(&room, &who), [Event::AveragePi { stage: 1, pi: 300.0 }]);
        }
    }

    #[test]
    fn a_player_who_leaves_before_or_after_picking_is_not_waited_for_or_counted() {
        for picks_first in [false, true] {
            let mut room = Room::new(3);
            room.race();
            if picks_first {
                room.act("g2", |l| l.picked(1, 900.0));
            }
            room.act("h", |l| l.picked(1, 100.0));
            room.pump(0.0);
            room.drop_guest("g2", 0.0);
            room.act("g1", |l| l.picked(1, 200.0));
            room.pump(0.0);
            assert!(room.all_got(&Event::AveragePi { stage: 1, pi: 150.0 }));
        }
        let mut room = Room::new(2);
        room.race();
        room.act("h", |l| l.picked(1, 100.0));
        room.drop_guest("g1", 0.0);
        assert!(room.all_got(&Event::AveragePi { stage: 1, pi: 100.0 }), "the last one missing left");
    }

    #[test]
    fn go_waits_for_every_ready() {
        let mut room = Room::new(2);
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
    fn a_draft_offer_reaches_every_guest() {
        let mut room = Room::new(2);
        room.race();
        room.act("h", |l| l.send_draft(0, vec!["engine".into(), "tyres".into()]));
        room.pump(0.0);
        assert_eq!(room.lobby("h").draft_cards(0), Some(vec!["engine".to_string(), "tyres".to_string()]));
        assert_eq!(room.lobby("g1").draft_cards(0), Some(vec!["engine".to_string(), "tyres".to_string()]));
        assert!(room.lobby("g1").draft_cards(1).is_none(), "only for that stage");
    }

    #[test]
    fn a_guest_waiting_for_the_offer_is_told_when_it_arrives() {
        let mut room = Room::new(2);
        room.race();
        room.act("g1", |l| l.await_draft(0));
        room.pump(0.0);
        assert!(!room.events("g1").iter().any(|e| matches!(e, Event::Draft { .. })));
        room.act("h", |l| l.send_draft(0, vec!["engine".into(), "tyres".into()]));
        room.pump(0.0);
        assert!(room.events("g1").contains(&Event::Draft { stage: 0 }));
        assert_eq!(room.lobby("g1").draft_cards(0), Some(vec!["engine".to_string(), "tyres".to_string()]));
    }

    #[test]
    fn a_draft_for_another_stage_does_not_cancel_a_guest_wait() {
        let mut room = Room::new(2);
        room.race();
        room.act("g1", |l| l.await_draft(0));
        room.pump(0.0);
        room.act("h", |l| l.send_draft(1, vec!["tyres".into()]));
        room.pump(0.0);
        assert!(!room.events("g1").iter().any(|e| matches!(e, Event::Draft { .. })));
        room.act("h", |l| l.send_draft(0, vec!["engine".into(), "tyres".into()]));
        room.pump(0.0);
        assert!(room.events("g1").contains(&Event::Draft { stage: 0 }));
    }

    #[test]
    fn any_beat_clears_the_stage() {
        for (beats, cleared) in [([false, true, false], true), ([false, false, false], false)] {
            let mut room = Room::new(3);
            room.race();
            for (w, beat) in ["h", "g1", "g2"].into_iter().zip(beats) {
                room.act(w, |l| l.finished(0, beat, 12.0, 5.0));
                room.pump(5.0);
            }
            assert!(room.all_got(&Event::Result { stage: 0, cleared }));
        }
    }

    #[test]
    fn the_wait_ends_thirty_seconds_after_the_first_finish() {
        let mut room = Room::new(2);
        room.race();
        room.act("g1", |l| l.finished(0, true, 12.0, 10.0));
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
        let mut room = Room::new(3);
        room.race();
        room.act("h", |l| l.finished(0, false, 12.0, 5.0));
        room.act("g1", |l| l.finished(0, true, 11.0, 5.0));
        room.pump(5.0);
        room.drop_guest("g2", 6.0);
        assert!(room.all_got(&Event::Result { stage: 0, cleared: true }));
        assert_eq!(room.lobby("g1").count(), 2);
    }

    #[test]
    fn only_the_host_can_quit_the_rally() {
        let mut room = Room::new(3);
        room.race();
        let queued = room.queue.len();
        room.act("g2", |l| l.over());
        assert_eq!(room.queue.len(), queued, "a guest's quit does nothing");
        assert!(room.lobby("h").still_driving().contains(&"g2".to_string()), "the guest is still racing");
        room.act("h", |l| l.over());
        room.pump(2.0);
        assert!(room.all_got(&Event::Over), "the host ends the rally for everyone");
    }

    #[test]
    fn the_host_leaving_ends_the_lobby() {
        let mut room = Room::new(3);
        room.act("h", |l| l.leave());
        room.pump(0.0);
        assert_eq!(room.events("g1"), vec![Event::Ended("The host left".into())]);
        assert_eq!(room.events("g2"), vec![Event::Ended("The host left".into())]);
        assert_eq!(room.lobby("g1").left("h", 0.0), vec![Out::Event(Event::Ended("The host left".into()))]);
    }

    fn hello_from(bake: &str) -> Vec<Out> {
        let mut host = Lobby::host("K7Q2", "h");
        host.set_bake("aaaa1111-v14-n1");
        let mut guest = Lobby::guest("K7Q2", "g", "h");
        guest.set_bake(bake);
        let Some(Out::Send { msg, .. }) = guest.joined("h").pop() else { panic!("a guest greets the host") };
        host.receive("g", msg, 0.0)
    }

    #[test]
    fn a_guest_on_a_different_bake_is_refused_and_told_both_keys() {
        assert_eq!(hello_from("bbbb2222-v14-n1"), vec![send(Some("g"), Msg::Refused("Different map data (yours bbbb2222, host aaaa1111)".into()))]);
    }

    #[test]
    fn a_guest_on_the_same_bake_joins() {
        assert_eq!(hello_from("aaaa1111-v14-n1"), vec![send(None, Msg::Members(vec!["h".into(), "g".into()]))]);
    }

    #[test]
    fn guest_poses_are_relayed_to_the_other_guests() {
        let mut room = Room::new(3);
        room.race();
        room.act("g1", |_| vec![send(None, Msg::Pose(pose("g1")))]);
        room.pump(1.0);
        for w in ["h", "g2"] {
            assert_eq!(room.lobby(w).poses(), vec![&pose("g1")]);
        }
        assert!(room.lobby("g1").poses().is_empty());
    }

    #[test]
    fn a_guest_cannot_send_a_pose_for_another_player() {
        let mut room = Room::new(3);
        room.race();
        room.act("g1", |_| vec![send(None, Msg::Pose(pose("g2")))]);
        room.pump(1.0);
        assert!(room.lobby("h").poses().is_empty());
        assert!(room.lobby("g2").poses().is_empty());
    }

    #[test]
    fn a_guests_dents_go_to_the_other_guests_and_only_under_its_own_name() {
        let mut lobby = Lobby::host("K7Q2", "h");
        for g in ["g1", "g2", "g3"] {
            lobby.receive(g, Msg::Hello { version: PROTOCOL, bake: String::new() }, 0.0);
        }
        let dents = CarDents { id: "g1".into(), bounds: [[-1.0; 3], [2.0; 3]], cm: vec![1, 2, 3] };
        let out = lobby.receive("g1", Msg::Dents(dents.clone()), 1.0);
        assert_eq!(out, vec![send(Some("g2"), Msg::Dents(dents.clone())), send(Some("g3"), Msg::Dents(dents.clone()))]);
        assert!(lobby.receive("g2", Msg::Dents(dents), 1.0).is_empty());
    }

    #[test]
    fn a_guest_forgets_the_pose_of_a_player_who_left() {
        let mut room = Room::new(3);
        room.race();
        room.act("g2", |_| vec![send(None, Msg::Pose(pose("g2")))]);
        room.pump(1.0);
        assert_eq!(room.lobby("g1").poses(), vec![&pose("g2")]);
        room.drop_guest("g2", 2.0);
        assert!(room.lobby("g1").poses().is_empty(), "the departed player's car is no longer shown");
    }

    #[test]
    fn still_driving_lists_who_has_not_finished() {
        let mut room = Room::new(3);
        room.race();
        assert_eq!(room.lobby("h").still_driving(), vec!["h", "g1", "g2"]);
        room.act("g1", |l| l.finished(0, false, 13.0, 5.0));
        room.act("h", |l| l.gave_up(0, 5.0));
        room.pump(5.0);
        assert_eq!(room.lobby("h").still_driving(), vec!["g2"]);
    }

    #[test]
    fn still_driving_is_exact_on_guests_too() {
        let mut room = Room::new(3);
        room.race();
        room.act("g1", |l| l.finished(0, false, 13.0, 5.0));
        room.act("h", |l| l.gave_up(0, 5.0));
        room.pump(5.0);
        for w in ["h", "g1", "g2"] {
            assert_eq!(room.lobby(w).still_driving(), vec!["g2"]);
        }
    }

    #[test]
    fn a_player_who_left_is_not_still_driving_in_later_stages() {
        let mut room = Room::new(4);
        room.race();
        room.drop_guest("g1", 3.0);
        for w in room.everyone() {
            room.act(&w, |l| l.finished(0, true, 12.0, 5.0));
            room.pump(5.0);
        }
        for w in room.everyone() {
            room.act(&w, |l| l.ready(1));
            room.pump(6.0);
        }
        for w in ["h", "g2", "g3"] {
            assert_eq!(room.lobby(w).still_driving(), ["h", "g2", "g3"], "{w}");
        }
    }

    #[test]
    fn wait_left_counts_down_from_the_first_finish() {
        let mut room = Room::new(3);
        room.race();
        assert_eq!(room.lobby("h").wait_left(5.0), None);
        room.act("g1", |l| l.finished(0, true, 12.0, 10.0));
        room.pump(10.0);
        for w in ["h", "g1", "g2"] {
            assert_eq!(room.lobby(w).wait_left(17.0), Some(23.0));
        }
        assert_eq!(room.lobby("h").wait_left(50.0), Some(0.0));
    }

    #[test]
    fn a_wreck_notifies_the_other_players_but_giving_up_does_not() {
        let mut room = Room::new(2);
        room.race();
        room.act("g1", |l| l.wrecked(0, 1.0));
        room.pump(1.0);
        assert_eq!(room.lobby("h").wreck_notice(1.0).as_deref(), Some("Player 2 wrecked"));
        assert!(room.lobby("g1").wreck_notice(1.0).is_none(), "the wrecked player is not notified");
        assert!(room.lobby("h").wreck_notice(1.0 + WRECK_NOTICE_S).is_none(), "the notice is short-lived");
        assert!(room.lobby("h").still_driving().contains(&"h".to_string()));
        assert!(!room.lobby("h").still_driving().contains(&"g1".to_string()));

        let mut room = Room::new(2);
        room.race();
        room.act("h", |l| l.wrecked(0, 2.0));
        room.pump(2.0);
        assert_eq!(room.lobby("g1").wreck_notice(2.0).as_deref(), Some("Player 1 wrecked"));
        assert!(room.lobby("h").wreck_notice(2.0).is_none());

        let mut room = Room::new(2);
        room.race();
        room.act("g1", |l| l.gave_up(0, 3.0));
        room.pump(3.0);
        assert!(room.lobby("h").wreck_notice(3.0).is_none(), "giving up is not a wreck notice");
    }

    #[test]
    fn standings_order_finishers_by_time_with_gave_up_and_timeouts_last_and_reach_everyone() {
        let mut room = Room::new(3);
        room.race();
        room.act("g1", |l| l.finished(0, true, 12.5, 5.0));
        room.pump(5.0);
        room.act("h", |l| l.finished(0, true, 10.2, 6.0));
        room.pump(6.0);
        room.act("g2", |l| l.gave_up(0, 7.0));
        room.pump(7.0);
        assert!(room.all_got(&Event::Result { stage: 0, cleared: true }));
        let want = [Standing { id: "h".into(), time: Some(10.2), out: None }, Standing { id: "g1".into(), time: Some(12.5), out: None }, Standing { id: "g2".into(), time: None, out: Some(Reason::Quit) }];
        for w in room.everyone() {
            assert_eq!(room.lobby(&w).standings(), want, "{w}");
        }

        let mut room = Room::new(2);
        room.race();
        room.act("g1", |l| l.finished(0, true, 11.0, 5.0));
        room.pump(5.0);
        room.act("h", |l| l.tick(5.0 + WAIT_S));
        room.pump(5.0 + WAIT_S);
        assert_eq!(
            room.lobby("h").standings(),
            [Standing { id: "g1".into(), time: Some(11.0), out: None }, Standing { id: "h".into(), time: None, out: Some(Reason::OutOfTime) }],
            "a racer still driving when the wait ends is a DNF"
        );
    }

    #[test]
    fn a_racer_who_leaves_mid_stage_stays_on_the_standings_as_a_dnf() {
        let mut room = Room::new(3);
        room.race();
        room.drop_guest("g2", 3.0);
        room.act("g1", |l| l.finished(0, true, 12.5, 5.0));
        room.pump(5.0);
        room.act("h", |l| l.finished(0, true, 10.2, 6.0));
        room.pump(6.0);
        assert_eq!(
            room.lobby("h").standings(),
            [Standing { id: "h".into(), time: Some(10.2), out: None }, Standing { id: "g1".into(), time: Some(12.5), out: None }, Standing { id: "g2".into(), time: None, out: Some(Reason::Quit) }]
        );
    }

    #[test]
    fn a_wreck_is_told_apart_from_giving_up_on_everyones_standings() {
        for who in ["h", "g1"] {
            let mut room = Room::new(2);
            room.race();
            room.act(who, |l| l.wrecked(0, 3.0));
            room.pump(3.0);
            let other = if who == "h" { "g1" } else { "h" };
            room.act(other, |l| l.finished(0, true, 11.0, 5.0));
            room.pump(5.0);
            for w in room.everyone() {
                assert_eq!(room.lobby(&w).standings()[1], Standing { id: who.into(), time: None, out: Some(Reason::Wrecked) }, "{w}");
            }
        }
    }

    #[test]
    fn a_standing_from_an_older_host_has_no_reason() {
        let old: Standing = serde_json::from_str(r#"{"id":"g1","time":null}"#).unwrap();
        assert_eq!(old, Standing { id: "g1".into(), time: None, out: None });
    }
}
