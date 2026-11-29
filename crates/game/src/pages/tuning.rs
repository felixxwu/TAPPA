//! The tune-car page: three handling sliders in [-1, 1] and a reset button.

use super::common::{back_button, frame, Page};
use ui::layout::Kind;
use ui::nav::{Nav, Opts};
use ui::theme::{self, Role};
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
    let mut page = Page::new(f.root);
    let mut order: Vec<Vec<NodeId>> = vec![];
    for (axis, v) in AXES.iter().zip(values) {
        let row = tree.add(Some(f.body), Kind::Panel);
        let h = tree.add(Some(row), Kind::HBox { sep: theme::GAP as f32 });
        let names = tree.add(Some(h), Kind::VBox { sep: 0.0 });
        tree.m(names).min[0] = 234.0;
        tree.label(names, axis.name, Role::Ink);
        tree.label(names, &signed(v), Role::Dim);
        let right = tree.add(Some(h), Kind::VBox { sep: 2.0 });
        tree.m(right).h_expand = true;
        let s = tree.add(Some(right), Kind::Slider { value: v, min: -1.0, max: 1.0, step: SLIDER_STEP, editable: true });
        tree.m(s).min[1] = 16.0;
        let ends = tree.add(Some(right), Kind::HBox { sep: 0.0 });
        let lo = tree.label(ends, axis.lo, Role::Dim);
        tree.m(lo).h_expand = true;
        tree.label(ends, axis.hi, Role::Dim);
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
