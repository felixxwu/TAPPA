//! Which sound each menu action calls for, and how soon one may repeat, so every menu sounds the same whatever drives it.

use super::common::{is_way_back, Page};
use super::spin::Cue;
use std::sync::LazyLock;
use ui::layout::Kind;
use ui::nav::{Action, Outcome};
use ui::Tree;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuSound {
    Move,
    Confirm,
    Back,
    Slider,
    Blocked,
    Reel(Cue),
}

impl MenuSound {
    pub fn of(tree: &Tree, page: &Page, action: Action, outcome: Outcome) -> Option<MenuSound> {
        match outcome {
            Outcome::Moved(_) => Some(MenuSound::Move),
            Outcome::Activated(n) => Some(match page.keys.iter().find(|k| k.0 == n) {
                Some((_, key)) if is_way_back(key, page.back_key.as_deref()) => MenuSound::Back,
                Some((_, key)) if key.starts_with("type:") => MenuSound::Move,
                _ => MenuSound::Confirm,
            }),
            Outcome::StartedTyping(_) | Outcome::StoppedTyping(_) => Some(MenuSound::Confirm),
            Outcome::Back => Some(MenuSound::Back),
            Outcome::Adjusted(..) => Some(MenuSound::Slider),
            Outcome::Ignored => {
                let on_slider = tree.focus.is_some_and(|f| matches!(tree.n(f).kind, Kind::Slider { .. }));
                let refused = action == Action::Accept || (on_slider && matches!(action, Action::Left | Action::Right));
                refused.then_some(MenuSound::Blocked)
            }
        }
    }

    pub fn row(self) -> Option<&'static str> {
        match self {
            MenuSound::Move => Some("menu_move"),
            MenuSound::Confirm => Some("menu_confirm"),
            MenuSound::Back => Some("menu_back"),
            MenuSound::Slider => Some("menu_slider"),
            MenuSound::Blocked => Some("menu_blocked"),
            MenuSound::Reel(_) => None,
        }
    }
}

pub struct Gaps {
    pub repeat_s: f64,
    pub blocked_s: f64,
}

pub static GAPS: LazyLock<Gaps> = LazyLock::new(|| {
    let c = config::Config::defaults();
    Gaps { repeat_s: c.f64("menu_sound_gap_s"), blocked_s: c.f64("menu_sound_blocked_gap_s") }
});

#[derive(Default)]
pub struct Gate {
    played: Vec<(MenuSound, f64)>,
}

impl Gate {
    pub fn pass(&mut self, sounds: Vec<MenuSound>, now_s: f64) -> Vec<MenuSound> {
        let mut out = vec![];
        for s in sounds {
            let gap = match s {
                MenuSound::Reel(_) => 0.0,
                MenuSound::Blocked => GAPS.blocked_s,
                _ => GAPS.repeat_s,
            };
            if out.contains(&s) || self.played.iter().any(|&(p, at)| p == s && now_s - at < gap) {
                continue;
            }
            self.played.retain(|p| p.0 != s);
            self.played.push((s, now_s));
            out.push(s);
        }
        out
    }
}
