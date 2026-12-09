//! The room-code page: one code row typed on a keyboard, or on a pad moved along with left and right and changed with up and down.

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

/// `code` and the cursor after a typed key: a code letter fills the cursor's slot and moves on, `back` clears the one before.
pub fn typed(code: &str, cursor: usize, key: &str) -> (String, usize) {
    let mut s = slots(code);
    let mut cursor = cursor.min(LEN - 1);
    if key == "back" {
        // On a filled last slot, Backspace clears it where it stands.
        if !(cursor == LEN - 1 && s[cursor].is_some()) {
            cursor = cursor.saturating_sub(1);
        }
        s[cursor] = None;
    } else if let Some(c) = key.chars().next().map(|c| c.to_ascii_uppercase()).filter(|c| key.len() == 1 && ALPHABET.contains(*c)) {
        s[cursor] = Some(c);
        cursor = (cursor + 1).min(LEN - 1);
    }
    (s.iter().map(|c| c.unwrap_or(' ')).collect(), cursor)
}

/// The code once every slot is filled.
pub fn complete(code: &str) -> Option<String> {
    slots(code).into_iter().collect()
}

/// The code as shown: blanks as `_`, the cursor's slot in brackets.
pub fn shown(code: &str, cursor: usize) -> String {
    let s = slots(code);
    let cell = |i: usize, c: Option<char>| {
        let c = c.unwrap_or('_');
        if i == cursor { format!("[{c}]") } else { c.to_string() }
    };
    s.iter().enumerate().map(|(i, c)| cell(i, *c)).collect::<Vec<_>>().join(" ")
}

pub fn page(code: &str, cursor: usize) -> RunPage {
    RunPage {
        id: "JoinCode".into(),
        title: "Join a lobby".into(),
        header: vec!["Type the room code your friend sees".into()],
        entries: vec![Entry::new("code", "Room code").value(&shown(code, cursor), Role::Gold).kind(Row::Code)],
        list: true,
        footer: vec![Entry::new("join", "Join"), Entry::new("back", "Back")],
        back_key: Some("back".into()),
        ..Default::default()
    }
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    super::run::build(tree, &page("K7", 2)).root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_fills_at_the_cursor_and_backspace_clears_behind_it() {
        let (mut code, mut cursor) = (String::new(), 0);
        for k in ["k", "7", "O", "q", "2", "x"] {
            (code, cursor) = typed(&code, cursor, k);
        }
        assert_eq!(complete(&code).as_deref(), Some("K7QX"), "a full code overtypes its last slot");
        (code, cursor) = typed(&code, cursor, "back");
        assert_eq!((code.as_str(), cursor), ("K7Q ", 3));
        (code, cursor) = typed(&code, cursor, "back");
        assert_eq!((code.as_str(), cursor), ("K7  ", 2));
    }

    #[test]
    fn the_cursor_slot_is_marked() {
        assert_eq!(shown("K7  ", 2), "K 7 [_] _");
    }
}
