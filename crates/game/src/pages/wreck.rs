//! The wrecked page: one Respawn card, which Back also triggers.

use super::common::{card_page, CardSpec, Entry, Page};
use ui::{NodeId, Tree};

pub fn build(tree: &mut Tree, last_point: &str) -> Page {
    let header = if last_point.is_empty() { "The engine gave up".to_string() } else { format!("The engine gave up. Back to {last_point}") };
    card_page(tree, &CardSpec { title: "Wrecked".into(), header: vec![header], entries: vec![Entry::new("respawn", "Respawn").icon("resume_run")], back_key: Some("respawn".into()), ..Default::default() })
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, "Pen y Garreg").root
}
