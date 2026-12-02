//! Decides which song segment sounds when (`music_director.gd`): the beat grid, song swaps at handoffs, stall recovery. Emits launches; the audio thread plays them.

use super::library::Library;
use super::schedule;
use gdcompat::Rng;
use serde_json::{json, Value};

pub const DEFAULT_VOLUME: f64 = 0.4;
pub const DEFAULT_MASTER_VOLUME: f64 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub struct Fire {
    pub song: String,
    pub segment: usize,
    pub from_offset: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MusicAction {
    Launch(Fire),
    StopAll,
}

/// What the game is showing this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context {
    pub in_scene: bool,
    pub menu_open: bool,
    pub loading: bool,
}

pub struct MusicDirector {
    pub library: Library,
    pub current_song: String,
    pub requested_song: String,
    pub current_segment: usize,
    pub next_handoff: f64,
    pub stall_recovery: bool,
    pub stall_threshold: f64,
    pub resume_stable: f64,
    pub audible: bool,
    pub actions: Vec<MusicAction>,
    now: f64,
    /// The song being left, and when the new one's first beat lands.
    outgoing: (String, f64),
    rally_song: String,
    menu_song: String,
    loading_active: bool,
    last_now: f64,
    suspended: bool,
    stable_sec: f64,
    rng: Rng,
}

impl MusicDirector {
    pub fn new(library: Library, rng: Rng, stall_threshold: f64, resume_stable: f64) -> MusicDirector {
        let mut d = MusicDirector {
            library,
            current_song: String::new(),
            requested_song: String::new(),
            current_segment: 0,
            next_handoff: 0.0,
            stall_recovery: false,
            stall_threshold,
            resume_stable,
            audible: false,
            actions: Vec::new(),
            now: 0.0,
            outgoing: Default::default(),
            rally_song: String::new(),
            menu_song: String::new(),
            loading_active: false,
            last_now: 0.0,
            suspended: false,
            stable_sec: 0.0,
            rng,
        };
        d.rally_song = d.pick(true, "");
        d.menu_song = d.pick(false, "");
        d
    }

    fn pick(&mut self, rally: bool, exclude: &str) -> String {
        let pool = if rally { &self.library.rally_pool } else { &self.library.menu_pool };
        let mut choices: Vec<&String> = pool.iter().collect();
        if choices.len() > 1 {
            choices.retain(|s| s.as_str() != exclude);
        }
        if choices.is_empty() {
            return String::new();
        }
        choices[self.rng.randi() as usize % choices.len()].clone()
    }

    fn bpm_for(&self, id: &str) -> f64 {
        self.library.song(id).map_or(0.0, |s| s.bpm)
    }

    fn segment_count(&self, id: &str) -> usize {
        self.library.song(id).map_or(1, |s| s.segments.max(1))
    }

    pub fn seed_grid(&mut self, now: f64, id: &str) {
        self.current_song = id.into();
        self.requested_song = id.into();
        self.current_segment = 0;
        self.next_handoff = schedule::seed_handoff(now, self.bpm_for(id));
        self.outgoing = Default::default();
    }

    /// Moves the grid on to `now`; returns the segment to start, if one is due.
    pub fn advance(&mut self, now: f64) -> Option<Fire> {
        if self.current_song.is_empty() {
            return None;
        }
        self.next_handoff = schedule::catch_up(self.next_handoff, now, self.bpm_for(&self.current_song));
        let (mut next_song, mut next_seg) = (self.current_song.clone(), (self.current_segment + 1) % self.segment_count(&self.current_song));
        if self.requested_song != self.current_song {
            next_song = self.requested_song.clone();
            next_seg = 0;
        }
        let in_bpm = self.bpm_for(&next_song);
        let start = schedule::fire_start(self.next_handoff, in_bpm);
        if !schedule::should_fire(now, start) {
            return None;
        }
        let late = schedule::late_by(now, start, in_bpm);
        if next_song != self.current_song {
            self.outgoing = (self.current_song.clone(), self.next_handoff);
        }
        self.current_song = next_song.clone();
        self.current_segment = next_seg;
        self.next_handoff = schedule::advance_handoff(self.next_handoff, in_bpm);
        Some(Fire { song: next_song, segment: next_seg, from_offset: late })
    }

    fn launch(&mut self, song: &str, segment: usize, from_offset: f64) {
        if self.audible {
            self.actions.push(MusicAction::Launch(Fire { song: song.into(), segment, from_offset }));
        }
    }

    pub fn play_song(&mut self, id: &str) {
        self.requested_song = id.into();
        if self.current_song.is_empty() {
            self.seed_grid(self.now, id);
            self.launch(id, 0, 0.0);
        }
    }

    fn song_for_context(&mut self, menu_open: bool) -> String {
        if menu_open {
            if self.menu_song.is_empty() {
                self.menu_song = self.pick(false, "");
            }
            self.menu_song.clone()
        } else {
            if self.rally_song.is_empty() {
                self.rally_song = self.pick(true, "");
            }
            self.rally_song.clone()
        }
    }

    pub fn update_for_context(&mut self, menu_open: bool) {
        let want = self.song_for_context(menu_open);
        if !want.is_empty() && want != self.requested_song {
            self.play_song(&want);
        }
    }

    fn stop_voices(&mut self) {
        self.current_song.clear();
        self.requested_song.clear();
        if self.audible {
            self.actions.push(MusicAction::StopAll);
        }
    }

    /// One frame at time `now`.
    pub fn tick(&mut self, now: f64, ctx: Context) {
        self.now = now;
        let gap = now - self.last_now;
        let had_prev = self.last_now > 0.0;
        self.last_now = now;
        if ctx.loading && !self.loading_active {
            let (r, m) = (self.rally_song.clone(), self.menu_song.clone());
            self.rally_song = self.pick(true, &r);
            self.menu_song = self.pick(false, &m);
        }
        self.loading_active = ctx.loading;
        if self.stall_recovery && had_prev && gap > self.stall_threshold {
            self.stable_sec = 0.0;
            if !self.suspended {
                self.suspended = true;
                self.stop_voices();
            }
            return;
        }
        if self.suspended {
            self.stable_sec += gap;
            if self.stable_sec >= self.resume_stable && !ctx.loading {
                self.suspended = false;
                let want = self.song_for_context(ctx.menu_open);
                if !want.is_empty() {
                    self.seed_grid(now, &want);
                    self.launch(&want, 0, 0.0);
                }
            }
            return;
        }
        if ctx.in_scene {
            self.update_for_context(ctx.menu_open);
        }
        if let Some(f) = self.advance(now) {
            self.launch(&f.song, f.segment, f.from_offset);
        }
    }

    pub fn suspended(&self) -> bool {
        self.suspended
    }

    /// The title of the song being heard: a new song takes over on its first beat, not when its lead-in starts.
    pub fn song_title(&self) -> Option<&str> {
        let (old, until) = &self.outgoing;
        let id = if self.now < *until { old } else { &self.current_song };
        self.library.song(id).map(|s| s.title.as_str())
    }

    pub fn trace_state(&self) -> Value {
        json!({"song": self.current_song, "requested": self.requested_song, "segment": self.current_segment,
            "next_handoff": self.next_handoff, "now": self.now, "suspended": self.suspended})
    }
}
