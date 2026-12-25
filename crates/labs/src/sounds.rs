//! Stands in for the game's sound catalogue, so the shared driving sounds use the rows as edited on the sound page.

use std::cell::RefCell;
use std::collections::HashMap;
use synth::layer::LayerFrame;

thread_local! {
    static ROWS: RefCell<HashMap<String, LayerFrame>> = RefCell::default();
}

pub fn set(rows: impl Iterator<Item = (String, LayerFrame)>) {
    ROWS.with_borrow_mut(|held| *held = rows.collect());
}

pub fn layer(id: &str) -> Option<LayerFrame> {
    Some(ROWS.with_borrow(|rows| rows.get(id).copied()).unwrap_or_default())
}
