//! The tune-car page: three handling sliders in [-1, 1] and a reset button.

use super::common::{back_button, frame, slider_row, Page};
use ui::nav::{Nav, Opts};
use ui::theme;
use ui::{NodeId, Tree};

pub struct Axis {
    pub key: &'static str,
    pub name: &'static str,
    pub lo: &'static str,
    pub hi: &'static str,
}

pub const AXES: [Axis; 3] = [
    Axis { key: "grip_balance", name: "Grip balance", lo: "understeer", hi: "oversteer" },
    Axis { key: "brake_bias", name: "Brake bias", lo: "rearward", hi: "forward" },
    Axis { key: "aero_balance", name: "Aero balance", lo: "front", hi: "rear" },
];

pub const SLIDER_STEP: f32 = 0.05;

pub fn signed(v: f32) -> String {
    format!("{:+.2}", v)
}

pub fn build(tree: &mut Tree, values: [f32; 3]) -> Page {
    let f = frame(tree, "Tune car", Some(theme::px(560.0) as f32), true, 0.0);
    if let ui::layout::Kind::VBox { sep } = &mut tree.m(f.body).kind {
        *sep = 8.0;
    }
    let mut page = Page::new(f.root);
    let mut order: Vec<Vec<NodeId>> = vec![];
    for (axis, v) in AXES.iter().zip(values) {
        let (s, _) = slider_row(tree, f.body, axis.name, v, -1.0, 1.0, SLIDER_STEP, &signed(v), (axis.lo, axis.hi));
        page.key(s, axis.key);
        order.push(vec![s]);
    }
    let back = back_button(tree, f.actions, "< Back");
    let reset = back_button(tree, f.actions, "Reset to neutral");
    page.key(back, "back");
    page.key(reset, "reset");
    page.back_key = Some("back".into());
    order.push(vec![back, reset]);
    let first = page.keys.first().map(|k| k.0);
    Nav::attach(tree, f.root, Opts { first, has_back: true, no_grab: false, order });
    page
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, [0.0; 3]).root
}
