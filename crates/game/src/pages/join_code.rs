//! The room-code page: four slots, each stepped through the code alphabet with left and right, then Join.

use super::common::{Entry, Row};
use super::run::RunPage;
use ui::theme::Role;
use ui::{NodeId, Tree};

/// The letters a room code is made of (no 0/O or 1/I, which read alike).
pub const ALPHABET: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const LEN: usize = 4;

/// The code's slots; a blank slot is a space in the stored code.
pub fn slots(code: &str) -> [Option<char>; LEN] {
    let mut out = [None; LEN];
    for (o, c) in out.iter_mut().zip(code.chars()) {
        *o = (c != ' ').then_some(c);
    }
    out
}

/// `code` with slot `i` moved one letter along the alphabet; a blank slot starts at the end it is stepped from.
pub fn step(code: &str, i: usize, forward: bool) -> String {
    let abc: Vec<char> = ALPHABET.chars().collect();
    let mut s = slots(code);
    let Some(slot) = s.get_mut(i) else { return code.into() };
    let n = abc.len();
    let at = slot.and_then(|c| abc.iter().position(|&a| a == c));
    let next = match (at, forward) {
        (None, true) => 0,
        (None, false) => n - 1,
        (Some(a), true) => (a + 1) % n,
        (Some(a), false) => (a + n - 1) % n,
    };
    *slot = Some(abc[next]);
    s.iter().map(|c| c.unwrap_or(' ')).collect()
}

/// `code` after a typed key: a code letter fills the first blank slot, `back` clears the last filled one.
pub fn typed(code: &str, key: &str) -> String {
    let mut s = slots(code);
    if key == "back" {
        if let Some(last) = s.iter_mut().rev().find(|c| c.is_some()) {
            *last = None;
        }
    } else if let Some(c) = key.chars().next().map(|c| c.to_ascii_uppercase()).filter(|c| key.len() == 1 && ALPHABET.contains(*c)) {
        if let Some(blank) = s.iter_mut().find(|c| c.is_none()) {
            *blank = Some(c);
        }
    }
    s.iter().map(|c| c.unwrap_or(' ')).collect()
}

/// The code once every slot is filled.
pub fn complete(code: &str) -> Option<String> {
    slots(code).into_iter().collect()
}

pub fn page(code: &str) -> RunPage {
    let rows = slots(code).iter().enumerate().map(|(i, c)| Entry::new(&format!("slot{i}"), &format!("Letter {}", i + 1)).value(&c.map_or("-".into(), String::from), Role::Gold).kind(Row::Step)).collect();
    RunPage {
        id: "JoinCode".into(),
        title: "Join a lobby".into(),
        header: vec!["Enter the room code your friend sees".into()],
        entries: rows,
        list: true,
        footer: vec![Entry::new("join", "Join"), Entry::new("back", "Back")],
        back_key: Some("back".into()),
        ..Default::default()
    }
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    super::run::build(tree, &page("K7")).root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_fills_blanks_in_order_and_backspace_clears_the_last() {
        let mut code = String::new();
        for k in ["k", "7", "O", "q", "2", "x"] {
            code = typed(&code, k);
        }
        assert_eq!(complete(&code).as_deref(), Some("K7Q2"));
        code = typed(&code, "back");
        assert_eq!(code, "K7Q ");
    }
}
