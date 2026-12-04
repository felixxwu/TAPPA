//! The wrecked page: one Respawn card, which Back also triggers.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

pub fn build(tree: &mut Tree) -> Page {
    card_page(tree, &CardSpec { title: "Wrecked".into(), header: vec!["The engine gave up".into()], entries: vec![Entry::new("respawn", "Respawn").icon("resume_run")], back_key: Some("respawn".into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree).root
}
