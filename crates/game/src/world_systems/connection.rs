//! The link to other players: not connected, joining, failed, or in a lobby with the cars seen in it.

use super::run::lobby::Lobby;
use super::run::remote::Track;
use super::WorldSystems;
use std::collections::BTreeMap;

static NO_CARS: BTreeMap<String, Track> = BTreeMap::new();

#[derive(Default)]
pub(crate) enum Connection {
    #[default]
    Off,
    Connecting(String),
    Failed(String),
    In(Box<InLobby>),
}

pub(crate) struct InLobby {
    lobby: Lobby,
    remote: BTreeMap<String, Track>,
}

impl WorldSystems {
    pub fn lobby(&self) -> Option<&Lobby> {
        match &self.connection {
            Connection::In(i) => Some(&i.lobby),
            _ => None,
        }
    }

    pub fn lobby_mut(&mut self) -> Option<&mut Lobby> {
        match &mut self.connection {
            Connection::In(i) => Some(&mut i.lobby),
            _ => None,
        }
    }

    pub fn enter_lobby(&mut self, lobby: Lobby) {
        self.connection = Connection::In(Box::new(InLobby { lobby, remote: BTreeMap::new() }));
    }

    pub fn leave_lobby(&mut self) -> Option<Lobby> {
        match std::mem::take(&mut self.connection) {
            Connection::In(i) => Some(i.lobby),
            other => {
                self.connection = other;
                None
            }
        }
    }

    pub fn invited(&self) -> bool {
        self.lobby().is_some_and(|l| l.invite().is_some())
    }

    pub fn connecting(&self) -> Option<&str> {
        match &self.connection {
            Connection::Connecting(what) => Some(what),
            _ => None,
        }
    }

    pub fn lobby_error(&self) -> Option<&str> {
        match &self.connection {
            Connection::Failed(why) => Some(why),
            _ => None,
        }
    }

    pub fn fail_lobby(&mut self, why: String) {
        self.connection = Connection::Failed(why);
    }

    pub(crate) fn connect(&mut self, what: String) {
        self.connection = Connection::Connecting(what);
    }

    pub(crate) fn stop_connecting(&mut self) {
        if self.lobby().is_none() {
            self.connection = Connection::Off;
        }
    }

    pub fn remote(&self) -> &BTreeMap<String, Track> {
        match &self.connection {
            Connection::In(i) => &i.remote,
            _ => &NO_CARS,
        }
    }

    pub fn remote_mut(&mut self) -> Option<&mut BTreeMap<String, Track>> {
        match &mut self.connection {
            Connection::In(i) => Some(&mut i.remote),
            _ => None,
        }
    }

    pub(crate) fn forget_missing_cars(&mut self) {
        if let Connection::In(i) = &mut self.connection {
            i.remote.retain(|id, _| i.lobby.player_number(id) > 0);
        }
    }
}
