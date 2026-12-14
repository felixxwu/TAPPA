//! The car tuning page opened from the pause menu: grip, brake and aero balance sliders.

use super::common::{back_button, slider_row, Page};
use ui::layout::Kind;
use ui::nav::{Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

pub const RESET: &str = "reset";

pub const AXES: [(&str, &str, &str, &str); 3] = [
    ("grip_balance", "Handling", "Understeer", "Oversteer"),
    ("brake_bias", "Brake balance", "Rear", "Front"),
    ("aero_balance", "Aero grip", "Front", "Rear"),
];

pub fn shown(v: f32) -> String {
    let p = (v * 100.0).round() as i32;
    if p == 0 { "Neutral".into() } else { format!("{p:+}%") }
}

pub fn build(tree: &mut Tree, values: [f32; 3]) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    let dim = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(dim);
    tree.m(dim).color = theme::PANEL_DIM;
    let margin = tree.add(Some(root), Kind::Margin([24.0; 4]));
    tree.full_rect(margin);
    let col = tree.add(Some(margin), Kind::VBox { sep: 12.0 });
    let title = tree.title(col, "Tune car");
    if let Kind::Label { center, .. } = &mut tree.m(title).kind {
        *center = false;
    }
    let scroll = tree.add(Some(col), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    tree.m(scroll).v_expand = true;
    let menu = tree.add(Some(scroll), Kind::VBox { sep: 0.0 });
    tree.m(menu).h_expand = true;
    let page_box = tree.add(Some(menu), Kind::VBox { sep: 10.0 });
    let mut page = Page::new(root);
    let mut order: Vec<Vec<NodeId>> = vec![];
    tree.label(page_box, "Changes apply straight away to the car you are driving.", Role::Ink);
    for ((key, name, lo, hi), v) in AXES.into_iter().zip(values) {
        let (s, _) = slider_row(tree, page_box, name, v, -1.0, 1.0, 0.05, &shown(v), (lo, hi));
        page.key(s, key);
        order.push(vec![s]);
    }
    let b = back_button(tree, page_box, "Reset to car default");
    page.key(b, RESET);
    order.push(vec![b]);
    let back = back_button(tree, col, "< Back");
    page.key(back, "back");
    page.back_key = Some("back".into());
    order.push(vec![back]);
    Nav::attach(tree, root, Opts { first: None, has_back: true, no_grab: false, order });
    page
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, [0.0; 3]).root
}
