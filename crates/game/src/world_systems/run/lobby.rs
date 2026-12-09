//! A multiplayer lobby's shared state: who is in it, the rally they race, and when each stage starts and ends.
//! Pure and network-free: messages come in, messages to send and events for the game go out. The host decides.

use serde::{Deserialize, Serialize};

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
    Finished { stage: usize, beat: bool },
    GaveUp { stage: usize },
    Result { stage: usize, cleared: bool },
    Retry,
    Over,
    Leave,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pose {
    pub id: String,
    pub car: String,
    pub stage: usize,
    pub t: f64,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub speed: f32,
    pub steer: f32,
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
}

impl Lobby {
    pub fn host(_code: &str, _me: &str, _level: i64) -> Lobby {
        todo!()
    }

    pub fn guest(_code: &str, _me: &str, _host: &str, _level: i64) -> Lobby {
        todo!()
    }

    pub fn is_host(&self) -> bool {
        self.me == self.host
    }

    pub fn count(&self) -> usize {
        todo!()
    }

    pub fn min_level(&self) -> i64 {
        todo!()
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn joined(&mut self, _peer: &str) -> Vec<Out> {
        todo!()
    }

    pub fn left(&mut self, _peer: &str, _now: f64) -> Vec<Out> {
        todo!()
    }

    pub fn receive(&mut self, _from: &str, _msg: Msg, _now: f64) -> Vec<Out> {
        todo!()
    }

    pub fn tick(&mut self, _now: f64) -> Vec<Out> {
        todo!()
    }

    pub fn propose(&mut self, _opponent: &str, _seed: u64) -> Vec<Out> {
        todo!()
    }

    pub fn accept(&mut self, _car: &str) -> Vec<Out> {
        todo!()
    }

    pub fn decline(&mut self) -> Vec<Out> {
        todo!()
    }

    pub fn ready(&mut self, _stage: usize) -> Vec<Out> {
        todo!()
    }

    pub fn finished(&mut self, _stage: usize, _beat: bool, _now: f64) -> Vec<Out> {
        todo!()
    }

    pub fn gave_up(&mut self, _stage: usize, _now: f64) -> Vec<Out> {
        todo!()
    }

    pub fn retry(&mut self) -> Vec<Out> {
        todo!()
    }

    pub fn over(&mut self) -> Vec<Out> {
        todo!()
    }

    pub fn leave(&mut self) -> Vec<Out> {
        todo!()
    }

    pub fn poses(&self) -> Vec<&Pose> {
        todo!()
    }

    pub fn still_driving(&self) -> Vec<String> {
        todo!()
    }

    pub fn wait_left(&self, _now: f64) -> Option<f64> {
        todo!()
    }

    /// 1-based, in the order players joined; the host is 1.
    pub fn player_number(&self, _id: &str) -> usize {
        todo!()
    }
}
