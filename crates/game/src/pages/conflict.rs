//! The cloud-conflict prompt: which of two diverged saves to keep, as a confirm popup.

use super::confirm::{Action, ConfirmSpec};

pub struct Summary {
    pub local: String,
    pub cloud: String,
    pub cloud_device: String,
}

/// Decide later is first and the back action, so Back never overwrites either side.
pub fn spec(s: &Summary) -> ConfirmSpec {
    let device = if s.cloud_device.is_empty() { "another device" } else { &s.cloud_device };
    ConfirmSpec {
        title: "Your progress differs".into(),
        body: format!("This device: {}\nCloud (from {}): {}\n\nWhich one should be kept?", s.local, device, s.cloud),
        stats: Vec::new(),        actions: vec![Action::new("Decide later", "later"), Action::new("Use cloud", "use_cloud"), Action::new("Keep this device", "keep_local")],
        default_index: 0,
        back_index: 0,
    }
}

pub fn default_build(tree: &mut ui::Tree) -> ui::NodeId {
    let s = Summary { local: "£100".into(), cloud: "£250".into(), cloud_device: String::new() };
    super::confirm::build(tree, &spec(&s)).root
}
