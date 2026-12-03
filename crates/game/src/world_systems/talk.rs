//! Conversations the game queues for the shell to show in the dialogue page (nothing queues one yet).

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speaker {
    Tutor,
    Dispatcher,
    Recipient,
}

impl Speaker {
    /// The portrait's file name under `textures/npc/`.
    pub fn portrait(self) -> &'static str {
        match self {
            Speaker::Tutor => "tutorial",
            Speaker::Dispatcher => "dispatcher",
            Speaker::Recipient => "recipient",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub who: Speaker,
    pub pages: Vec<String>,
}

#[derive(Default)]
pub struct Talks {
    pub queue: VecDeque<Talk>,
}

impl crate::Game {
    pub fn say(&mut self, who: Speaker, pages: Vec<String>) {
        self.systems.talks.queue.push_back(Talk { who, pages });
    }

    pub fn next_talk(&mut self) -> Option<Talk> {
        self.systems.talks.queue.pop_front()
    }
}
