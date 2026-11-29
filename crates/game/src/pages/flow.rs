//! Writes a page the way `menu_flow.gd` records it: its title and class, the focused widget's name, and every box.

use ui::{NodeId, Tree};

/// "TITLE (Class)" for a page, the first title label under it.
pub fn page_id(tree: &Tree, root: NodeId, class: &str) -> String {
    let title = tree
        .descendants(root)
        .into_iter()
        .find_map(|i| match &tree.n(i).kind {
            ui::Kind::Label { text, mult, .. } if *mult == ui::theme::TITLE => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default();
    format!("{title} ({class})")
}

/// The focused widget's text, or its Godot class and "(Button)" style suffix when it has none.
pub fn focus_label(tree: &Tree) -> String {
    let Some(f) = tree.focus else { return String::new() };
    let n = tree.n(f);
    match &n.kind {
        ui::Kind::Button { text, .. } if !text.is_empty() => text.clone(),
        ui::Kind::Button { .. } => "Button".into(),
        ui::Kind::Slider { .. } => "HSlider".into(),
        _ => n.box_name(),
    }
}

/// `[name, [x, y, w, h]]` rows, rounded as the golden's are.
pub fn boxes(tree: &Tree, root: NodeId) -> Vec<(String, [i64; 4])> {
    tree.boxes(root).into_iter().map(|(n, r)| (n, [r.x.round() as i64, r.y.round() as i64, r.w.round() as i64, r.h.round() as i64])).collect()
}
