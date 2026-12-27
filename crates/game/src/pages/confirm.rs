//! The modal popup (`ConfirmSpec`): a title, a body, and a row of buttons; one at a time, Back picks the back action.

use super::common::{wrapped, Page};
use crate::world_systems::run::compare::Stat;
use ui::layout::{Align, Kind};
use ui::nav::{Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

#[derive(Clone, Debug)]
pub struct Action {
    pub label: String,
    pub key: String,
    pub disabled: bool,
    pub danger: bool,
}

impl Action {
    pub fn new(label: &str, key: &str) -> Action {
        Action { label: label.into(), key: key.into(), disabled: false, danger: false }
    }

    pub fn danger(mut self) -> Action {
        self.danger = true;
        self
    }
}

#[derive(Clone, Debug)]
pub struct ConfirmSpec {
    pub title: String,
    pub body: String,
    pub stats: Vec<Stat>,
    pub actions: Vec<Action>,
    pub default_index: usize,
    pub back_index: i32,
}

pub const RESTART_YES: &str = "restart_yes";
pub const PANEL_WIDTH: f32 = 632.0;
const POPUP_PAD: f32 = 24.0;
const VALUE_W: f32 = 110.0;
const VALUE_MIN_W: f32 = 60.0;
const NAME_W: f32 = 322.0;

pub fn open(tree: &mut Tree, spec: &ConfirmSpec, allow_stack: bool) -> Option<Page> {
    if !allow_stack && tree.modal_open().is_some() {
        return None;
    }
    Some(build(tree, spec))
}

pub fn build(tree: &mut Tree, spec: &ConfirmSpec) -> Page {
    let root = tree.add(None, Kind::Layer);
    tree.full_rect(root);
    let dim = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(dim);
    tree.m(dim).color = theme::MODAL_DIM;
    let center = tree.add(Some(root), Kind::Center);
    tree.full_rect(center);
    tree.m(center).shrink_w = true;
    let panel = tree.add(Some(center), Kind::Panel);
    tree.m(panel).style = Some(theme::panel_box(1.0, POPUP_PAD as i32));
    let v = tree.add(Some(panel), Kind::VBox { sep: theme::GAP as f32 });
    tree.m(v).min[0] = PANEL_WIDTH;
    tree.m(v).shrink_w = true;
    let title = tree.title(v, &spec.title);
    wrapped(tree, title);
    if !spec.body.is_empty() {
        let body = tree.label(v, &spec.body, Role::Ink);
        if let Kind::Label { wrap, center, .. } = &mut tree.m(body).kind {
            *wrap = true;
            *center = true;
        }
    }
    if !spec.stats.is_empty() {
        let table = tree.add(Some(v), Kind::VBox { sep: 2.0 });
        for s in &spec.stats {
            let line = tree.add(Some(table), Kind::HBox { sep: theme::GAP as f32 });
            let left = tree.add(Some(line), Kind::Flow { sep: 0.0, dots: true, clear_corner: false });
            tree.m(left).h_expand = true;
            tree.m(left).ratio = NAME_W;
            let name = tree.label(left, &s.name, Role::Muted);
            wrapped(tree, name);
            let before = tree.label(line, &s.before, if s.before.starts_with("PI ") { Role::Accent } else { Role::Ink });
            value_column(tree, before);
            let role = match s.better {
                Some(true) => Role::Green,
                Some(false) => Role::Red,
                None => Role::Dim,
            };
            let arrow = tree.add(Some(line), Kind::Chevron);
            tree.m(arrow).color = theme::role_color(if s.better.is_some() { role } else { Role::Muted });
            let after = tree.label(line, &s.after, role);
            value_column(tree, after);
        }
    }
    let row = tree.add(Some(v), Kind::HBox { sep: theme::GAP as f32 });
    let mut page = Page::new(root);
    let mut buttons = vec![];
    for a in &spec.actions {
        let b = tree.row_button(row, &theme::caps(&a.label));
        tree.m(b).min[1] = theme::MENU_ROW_H as f32;
        tree.m(b).h_expand = true;
        tree.m(b).wrap_text = true;
        if let Kind::Button { disabled, .. } = &mut tree.m(b).kind {
            *disabled = a.disabled;
        }
        if a.danger {
            tree.m(b).color = theme::RED;
        }
        page.key(b, &a.key);
        buttons.push(b);
    }
    let usable = |i: usize| spec.actions.get(i).is_some_and(|a| !a.disabled);
    let first = if usable(spec.default_index) { Some(buttons[spec.default_index]) } else { spec.actions.iter().position(|a| !a.disabled).map(|i| buttons[i]) };
    let back = if spec.back_index >= 0 { spec.back_index as usize } else { 0 };
    page.back_key = spec.actions.get(back).map(|a| a.key.clone());
    tree.modals.push(root);
    Nav::attach(tree, root, Opts { first, has_back: true, order: vec![buttons], ..Default::default() });
    page
}

fn value_column(tree: &mut Tree, value: NodeId) {
    wrapped(tree, value);
    let n = tree.m(value);
    (n.min[0], n.h_expand, n.ratio, n.v_align) = (VALUE_MIN_W, true, VALUE_W, Align::Center);
}

pub fn dismiss(tree: &mut Tree, page: &Page) {
    tree.modals.retain(|&m| m != page.root);
    tree.queue_free(page.root);
}

pub fn default_build(tree: &mut Tree) -> NodeId {
    build(tree, &wipe_progress("This clears every save.")).root
}

pub fn wipe_progress(body: &str) -> ConfirmSpec {
    ConfirmSpec {
        title: "Wipe all progress?".into(),
        body: body.into(),
        stats: Vec::new(),
        actions: vec![Action::new("Cancel", "cancel"), Action::new("Wipe everything", "wipe").danger()],
        default_index: 0,
        back_index: 0,
    }
}

pub fn restart_stage(retries: i64) -> ConfirmSpec {
    let body = if retries > 1 { format!("This uses up one of this stage's {retries} free retries.") } else { "This uses up this stage's last free retry.".into() };
    ConfirmSpec {
        title: "Restart stage?".into(),
        body,
        stats: Vec::new(),
        actions: vec![Action::new("Cancel", "cancel"), Action::new("Use 1 retry", RESTART_YES)],
        default_index: 0,
        back_index: 0,
    }
}

pub fn wheel_step(step: crate::input::wheel::Step, error: &str) -> ConfirmSpec {
    let advance = if matches!(step, crate::input::wheel::Step::Button(_)) { "Skip" } else { "Next" };
    let body = if error.is_empty() { step.prompt().to_string() } else { format!("{error}\n{}", step.prompt()) };
    ConfirmSpec {
        title: "Set up your wheel".into(),
        body,
        stats: Vec::new(),
        actions: vec![Action::new(advance, "wheel_next"), Action::new("Cancel", "wheel_cancel")],
        default_index: 0,
        back_index: 1,
    }
}

pub fn wheel_done() -> ConfirmSpec {
    ConfirmSpec {
        title: "Wheel ready".into(),
        body: "Your wheel steers, and its buttons work in menus and for gears.".into(),
        stats: Vec::new(),
        actions: vec![Action::new("OK", "ok")],
        default_index: 0,
        back_index: 0,
    }
}

pub fn ffb_failed(error: &str) -> ConfirmSpec {
    ConfirmSpec {
        title: "Wheel force feedback failed".into(),
        body: format!("The wheel could not be opened for force feedback: {error}. Close any other program or game window using the wheel, then retry."),
        stats: Vec::new(),
        actions: vec![Action::new("Retry", "ffb_retry"), Action::new("Don't use my wheel", "ffb_wheel_off")],
        default_index: 0,
        back_index: 1,
    }
}
