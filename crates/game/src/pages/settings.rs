//! The settings menu: the category list and its sub-pages, laid out like the Godot menu, plus its back-stepping state.

use super::common::{back_button, slider_row, Page};
use ui::layout::{Align, Kind};
use ui::nav::{Nav, Opts};
use ui::theme::{self, Role};
use ui::{NodeId, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    List,
    Audio,
    Display,
    Camera,
    Controls,
    Schemes,
    Account,
    Reset,
    Dev,
}

/// Which sub-page is showing; Back steps out of a sub-page to the list, then out of the menu.
pub struct Settings {
    pub page: SettingsPage,
}

impl Settings {
    pub fn new() -> Settings {
        Settings { page: SettingsPage::List }
    }

    /// `true` when it stepped back within the menu, `false` when the menu itself should close.
    pub fn go_back(&mut self) -> bool {
        let stepped = self.page != SettingsPage::List;
        self.page = SettingsPage::List;
        stepped
    }

    /// A category button's key, to the page it opens.
    pub fn open(&mut self, key: &str) {
        self.page = match key {
            "audio" => SettingsPage::Audio,
            "display" => SettingsPage::Display,
            "camera" => SettingsPage::Camera,
            "controls" => SettingsPage::Controls,
            "schemes" => SettingsPage::Schemes,
            "account" => SettingsPage::Account,
            "reset" => SettingsPage::Reset,
            "dev" => SettingsPage::Dev,
            _ => SettingsPage::List,
        };
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings::new()
    }
}

pub const CATEGORIES: [(&str, &str); 7] = [
    ("audio", "Audio"),
    ("display", "Display"),
    ("camera", "Camera"),
    ("controls", "Key bindings"),
    ("schemes", "Mobile controls"),
    ("account", "Account"),
    ("reset", "Reset progress"),
];

pub const FPS_OPTIONS: [(i64, &str, &str); 3] = [
    (30, "30 FPS", "Battery-friendly; easiest on phones."),
    (60, "60 FPS", "The standard cap."),
    (crate::shell::fps::UNCAPPED, "Uncapped", "No limit — as fast as the hardware allows."),
];

pub const CAMERA_OPTIONS: [(i64, &str, &str); 2] = [
    (0, "Chase", "Third-person camera that follows behind the car."),
    (1, "Bonnet", "Hood-mounted view looking straight ahead."),
];

pub const SCHEME_OPTIONS: [(i64, &str, &str); 6] = [
    (1, "Buttons, gas and brake", "Left and right steer buttons, with gas and brake pedals."),
    (0, "Slider, gas and brake", "A steering slider, with gas and brake pedals."),
    (3, "Buttons, auto gas", "Steer buttons and brake; the throttle is automatic."),
    (2, "Slider, auto gas", "A steering slider and brake; the throttle is automatic."),
    (4, "Tap to steer", "Tap the left or right half to steer; both at once brakes."),
    (5, "Tilt", "Tilt the phone to steer, with gas and brake pedals."),
];

pub const BINDINGS: [(&str, &str, &str); 9] = [
    ("accelerate", "Accelerate", "W|Right trigger"),
    ("brake_reverse", "Brake / Reverse", "S|Left trigger"),
    ("steer_left", "Steer left", "A|Left stick left"),
    ("steer_right", "Steer right", "D|Left stick right"),
    ("handbrake", "Handbrake", "Space|A / Cross"),
    ("nitrous", "Nitrous", "Shift|X / Square"),
    ("cycle_camera", "Cycle camera", "C|Y / Triangle"),
    ("reset_to_road", "Reset to road", "R|Left Bumper"),
    ("pause", "Pause", "Escape|Start"),
];

pub const DEV_MONEY_GRANT: i64 = 10000;

pub const RESET_WARNING: &str = "Start a brand new game. Your world, cars, parts, money and checkpoints are erased — on this device and, while you are signed in, in the cloud. This cannot be undone.";

#[derive(Clone, Debug)]
pub struct SettingsModel {
    pub master: f32,
    pub music: f32,
    pub fps: i64,
    pub camera: i64,
    pub scheme: i64,
    pub dev: bool,
    pub dev_weather: String,
    pub dev_rally: String,
    pub teleport_anywhere: bool,
}

impl Default for SettingsModel {
    fn default() -> Self {
        SettingsModel { master: 1.0, music: 0.45, fps: 60, camera: 0, scheme: 1, dev: false, dev_weather: "Auto".into(), dev_rally: "None".into(), teleport_anywhere: false }
    }
}

fn percent(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as i32)
}

/// The settings panel: a SETTINGS title, the page in a scroll, and one Back button along the bottom.
pub fn build(tree: &mut Tree, which: SettingsPage, m: &SettingsModel) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    let dim = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(dim);
    tree.m(dim).color = theme::PANEL_DIM;
    let margin = tree.add(Some(root), Kind::Margin([24.0; 4]));
    tree.full_rect(margin);
    let col = tree.add(Some(margin), Kind::VBox { sep: 12.0 });
    let title = tree.title(col, "Settings");
    if let ui::layout::Kind::Label { center, .. } = &mut tree.m(title).kind {
        *center = false;
    }
    let scroll = tree.add(Some(col), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    tree.m(scroll).v_expand = true;
    let menu = tree.add(Some(scroll), Kind::VBox { sep: 0.0 });
    tree.m(menu).h_expand = true;
    let page_box = tree.add(Some(menu), Kind::VBox { sep: 10.0 });
    let mut page = Page::new(root);
    let mut order: Vec<Vec<NodeId>> = vec![];
    let first = None;
    match which {
        SettingsPage::List => {
            let mut cats: Vec<(&str, &str)> = CATEGORIES.to_vec();
            if m.dev {
                cats.push(("dev", "Dev"));
            }
            for pair in cats.chunks(2) {
                let row = tree.add(Some(page_box), Kind::HBox { sep: 10.0 });
                let mut ids = vec![];
                for (key, name) in pair {
                    let b = back_button(tree, row, &format!("{name}  >"));
                    tree.m(b).h_expand = true;
                    page.key(b, key);
                    ids.push(b);
                }
                order.push(ids);
            }
        }
        SettingsPage::Audio => {
            heading(tree, page_box, "Audio", Some("Set the volume levels:"));
            for (key, name, v) in [("master", "Master", m.master), ("music", "Music", m.music)] {
                let (s, _) = slider_row(tree, page_box, name, v, 0.0, 1.0, 0.05, &percent(v), ("", ""));
                page.key(s, key);
                order.push(vec![s]);
            }
        }
        SettingsPage::Display => options(tree, &mut page, page_box, "Display", "Limit the frame rate:", &FPS_OPTIONS, m.fps, &mut order),
        SettingsPage::Camera => options(tree, &mut page, page_box, "Camera", "Pick your camera angle:", &CAMERA_OPTIONS, m.camera, &mut order),
        SettingsPage::Schemes => options(tree, &mut page, page_box, "Mobile controls", "Pick how the touch controls work:", &SCHEME_OPTIONS, m.scheme, &mut order),
        SettingsPage::Reset => {
            heading(tree, page_box, "Reset progress", None);
            let w = tree.label(page_box, RESET_WARNING, Role::Ink);
            if let Kind::Label { wrap, .. } = &mut tree.m(w).kind {
                *wrap = true;
            }
            let b = back_button(tree, page_box, "Wipe all progress");
            page.key(b, "wipe");
            order.push(vec![b]);
        }
        SettingsPage::Controls => {
            heading(tree, page_box, "Key bindings", Some("Tap a binding, then press a key or button. Esc cancels."));
            let w = theme::px(168.0) as f32;
            let head = tree.add(Some(page_box), Kind::HBox { sep: 8.0 });
            let spacer = tree.add(Some(head), Kind::Control);
            tree.m(spacer).h_expand = true;
            for caption in ["Keyboard", "Controller"] {
                let l = tree.label(head, caption, Role::Ink);
                tree.m(l).min[0] = w;
                if let Kind::Label { center, .. } = &mut tree.m(l).kind {
                    *center = true;
                }
            }
            for (action, name, binds) in BINDINGS {
                let row = tree.add(Some(page_box), Kind::HBox { sep: 8.0 });
                let l = tree.label(row, name, Role::Ink);
                tree.m(l).h_expand = true;
                tree.m(l).v_align = Align::Center;
                let mut ids = vec![];
                for (slot, text) in ["keyboard", "controller"].into_iter().zip(binds.split('|')) {
                    let b = back_button(tree, row, text);
                    tree.m(b).min[0] = w;
                    page.key(b, &format!("{slot}:{action}"));
                    ids.push(b);
                }
                order.push(ids);
            }
            let b = back_button(tree, page_box, "Reset to defaults");
            page.key(b, "reset_bindings");
            order.push(vec![b]);
        }
        SettingsPage::Dev => {
            heading(tree, page_box, "Dev", Some("Developer actions."));
            let teleport = format!("Teleport anywhere: {}", if m.teleport_anywhere { "on" } else { "off" });
            for (key, text) in [
                ("dev_money", format!("Add \u{a3}{DEV_MONEY_GRANT}")),
                ("dev_unlock", "Unlock whole map".to_string()),
                ("dev_weather", format!("Weather: {}", m.dev_weather)),
                ("dev_rally", format!("Rally: {}", m.dev_rally)),
                ("dev_teleport", teleport),
            ] {
                let b = back_button(tree, page_box, &text);
                page.key(b, key);
                order.push(vec![b]);
            }
        }
        SettingsPage::Account => {
            heading(tree, page_box, "Not built yet", None);
        }
    }
    let back = back_button(tree, col, "< Back");
    page.key(back, "back");
    page.back_key = Some("back".into());
    order.push(vec![back]);
    Nav::attach(tree, root, Opts { first, has_back: true, no_grab: false, order });
    page
}

fn heading(tree: &mut Tree, parent: NodeId, title: &str, sub: Option<&str>) {
    tree.label(parent, title, Role::Ink);
    if let Some(s) = sub {
        tree.label(parent, s, Role::Ink);
    }
}

/// The name-and-blurb rows of the display, camera and scheme pages; the chosen one is highlighted and opens the cursor.
#[allow(clippy::too_many_arguments)]
fn options(tree: &mut Tree, page: &mut Page, parent: NodeId, title: &str, sub: &str, opts: &[(i64, &str, &str)], chosen: i64, order: &mut Vec<Vec<NodeId>>) {
    heading(tree, parent, title, Some(sub));
    for (value, name, desc) in opts {
        let row = tree.add(Some(parent), Kind::Control);
        tree.m(row).min[1] = theme::px(64.0) as f32;
        let b = tree.add(Some(row), Kind::Button { text: String::new(), disabled: false, mult: theme::BODY });
        tree.full_rect(b);
        if *value == chosen {
            tree.m(b).style = Some(theme::mark_selected(true).0);
        }
        for (i, (t, role)) in [(name, Role::Ink), (desc, Role::Ink)].into_iter().enumerate() {
            let l = tree.label(row, t, role);
            let y = 8.0 + 24.0 * i as f32;
            tree.m(l).anchors = [0.0, 0.0, 1.0, 0.0];
            tree.m(l).offsets = [12.0, y, -12.0, y];
            tree.m(l).h_align = Align::Fill;
        }
        page.key(b, &format!("option:{value}"));
        order.push(vec![b]);
    }
}

pub fn build_list(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::List, &SettingsModel::default()).root
}
pub fn build_audio(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Audio, &SettingsModel::default()).root
}
pub fn build_display(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Display, &SettingsModel::default()).root
}
pub fn build_camera(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Camera, &SettingsModel::default()).root
}
pub fn build_schemes(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Schemes, &SettingsModel::default()).root
}
pub fn build_reset(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Reset, &SettingsModel::default()).root
}
pub fn build_controls(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Controls, &SettingsModel::default()).root
}
pub fn build_dev(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Dev, &SettingsModel::default()).root
}
