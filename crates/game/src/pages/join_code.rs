//! The room-code page: the code typed on a keyboard, a controller or an on-screen QWERTY keypad.

use super::common::Entry;
use super::run::RunPage;
use ui::{NodeId, Tree};

pub const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
pub const LEN: usize = 4;

pub fn slots(code: &str) -> [Option<char>; LEN] {
    let mut out = [None; LEN];
    for (o, c) in out.iter_mut().zip(code.chars()) {
        *o = (c != ' ').then_some(c);
    }
    out
}

pub fn typed(code: &str, cursor: usize, key: &str) -> (String, usize) {
    let mut s = slots(code);
    let mut cursor = cursor.min(LEN - 1);
    if key == "back" {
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

pub fn complete(code: &str) -> Option<String> {
    slots(code).into_iter().collect()
}

pub fn first_gap(code: &str) -> Option<usize> {
    slots(code).iter().position(Option::is_none)
}

pub fn cells(code: &str, cursor: usize) -> Vec<(String, bool)> {
    slots(code).iter().enumerate().map(|(i, c)| (c.map_or(String::new(), String::from), i == cursor)).collect()
}

pub fn keypad() -> Vec<Vec<Entry>> {
    let mut rows: Vec<Vec<Entry>> = ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"]
        .iter()
        .map(|row| row.chars().map(|c| Entry::new(&format!("type:{}", c.to_ascii_lowercase()), &c.to_string())).collect())
        .collect();
    if let Some(bottom) = rows.last_mut() {
        bottom.push(Entry::new("type:back", "Delete"));
    }
    rows
}

pub fn page(code: &str, cursor: usize) -> RunPage {
    let join = Entry::new("join", "Join").main();
    RunPage {
        id: "JoinCode".into(),
        title: "Join a lobby".into(),
        header: vec!["Type the room code your friend sees".into()],
        cells: cells(code, cursor),
        keypad: keypad(),
        list: true,
        footer: vec![Entry::new("back", "< Back"), if complete(code).is_some() { join } else { join.greyed() }],
        back_key: Some("back".into()),
        ..Default::default()
    }
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    super::run::build(tree, &page("QW", 2)).root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_fills_at_the_cursor_and_backspace_clears_behind_it() {
        let (mut code, mut cursor) = (String::new(), 0);
        for k in ["k", "a", "o", "q", "m", "x"] {
            (code, cursor) = typed(&code, cursor, k);
        }
        assert_eq!(complete(&code).as_deref(), Some("KAOX"), "a full code overtypes its last slot");
        (code, cursor) = typed(&code, cursor, "back");
        assert_eq!((code.as_str(), cursor), ("KAO ", 3));
        (code, cursor) = typed(&code, cursor, "back");
        assert_eq!((code.as_str(), cursor), ("KA  ", 2));
        assert_eq!(typed("KA  ", 2, "9").0, "KA  ", "digits are not code letters");
    }

    #[test]
    fn a_gap_is_found_only_while_the_code_is_incomplete() {
        assert_eq!(first_gap("KA  "), Some(2));
        assert_eq!(first_gap(""), Some(0));
        assert_eq!(first_gap("KAOX"), None);
    }

    #[test]
    fn the_cursor_slot_is_marked() {
        let cells = cells("KA  ", 2);
        assert_eq!(cells.iter().position(|c| c.1), Some(2));
        assert_eq!(cells.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["K", "A", "", ""]);
    }

    #[test]
    fn the_keypad_puts_the_alphabet_in_qwerty_rows_with_delete_on_the_bottom_row() {
        let keys: String = keypad().iter().flatten().filter(|e| e.title.len() == 1).map(|e| e.title.clone()).collect();
        assert_eq!(keys, "QWERTYUIOPASDFGHJKLZXCVBNM");
        let mut shown: Vec<char> = keys.chars().collect();
        let mut alphabet: Vec<char> = ALPHABET.chars().collect();
        shown.sort();
        alphabet.sort();
        assert_eq!(shown, alphabet, "every code letter appears once");
        assert_eq!(keypad().last().and_then(|r| r.last()).map(|e| (e.key.as_str(), e.title.as_str())), Some(("type:back", "Delete")));
    }
}
