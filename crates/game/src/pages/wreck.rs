//! The wrecked page: one Respawn card, which Back also triggers.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

pub fn build(tree: &mut Tree) -> Page {
    card_page(tree, &CardSpec { title: "Wrecked".into(), entries: vec![Entry::new("respawn", "Respawn").icon("reset_road")], back_key: Some("respawn".into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree).root
}
