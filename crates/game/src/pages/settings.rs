//! The settings menu: the category list and its sub-pages, plus its back-stepping state.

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
    FrameRate,
    Camera,
    Controls,
    Bindings,
    Wheel,
    Devices,
    Device(usize),
    Schemes,
    Account,
    Reset,
    Dev,
}

pub struct Settings {
    pub page: SettingsPage,
}

impl Settings {
    pub fn new() -> Settings {
        Settings { page: SettingsPage::List }
    }

    pub fn go_back(&mut self) -> bool {
        let stepped = self.page != SettingsPage::List;
        self.page = match self.page {
            SettingsPage::Device(_) => SettingsPage::Devices,
            SettingsPage::Bindings | SettingsPage::Wheel | SettingsPage::Devices => SettingsPage::Controls,
            SettingsPage::FrameRate => SettingsPage::Display,
            _ => SettingsPage::List,
        };
        stepped
    }

    pub fn open(&mut self, key: &str) {
        self.page = match key {
            "audio" => SettingsPage::Audio,
            "display" => SettingsPage::Display,
            "frame_rate" => SettingsPage::FrameRate,
            "camera" => SettingsPage::Camera,
            "controls" => SettingsPage::Controls,
            "bindings" => SettingsPage::Bindings,
            "wheel" => SettingsPage::Wheel,
            "devices" => SettingsPage::Devices,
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
    ("controls", "Controls"),
    ("schemes", "Mobile controls"),
    ("account", "Account"),
    ("reset", "Reset progress"),
];

pub const FPS_OPTIONS: [(i64, &str, &str); 4] = [
    (crate::shell::fps::AUTO, "Auto", "Matches your monitor's refresh rate."),
    (30, "30 FPS", "Battery-friendly; easiest on phones."),
    (60, "60 FPS", "The standard cap."),
    (crate::shell::fps::UNCAPPED, "Uncapped", "No limit — as fast as the hardware allows."),
];

pub const CAMERA_OPTIONS: [(i64, &str, &str); 3] = [
    (0, "Chase", "Third-person camera that follows behind the car."),
    (1, "Bonnet", "Hood-mounted view looking straight ahead."),
    (2, "Cockpit", "From the driver's seat, with dash and steering wheel."),
];

pub const SCHEME_OPTIONS: [(i64, &str, &str); 6] = [
    (1, "Steer buttons + Gas/Brake", "Left/Right buttons steer; tap Gas and Brake."),
    (0, "Slider + Gas/Brake", "Drag the slider to steer; tap Gas and Brake."),
    (2, "Slider + Brake (auto gas)", "Drag the slider to steer; auto throttle, tap Brake."),
    (3, "Steer buttons + Brake (auto gas)", "Left/Right buttons steer; auto throttle, tap Brake."),
    (4, "Simple Left / Right (auto gas)", "Tap the left/right side to steer; both = brake; auto throttle."),
    (5, "Tilt steering + Gas/Brake", "Tilt the phone to steer; tap Gas and Brake."),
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

pub const WHEEL_LOCK_RANGE: (f32, f32) = (0.3, 1.0);
pub const WHEEL_DEADZONE_RANGE: (f32, f32) = (0.0, 0.2);
pub const PEDAL_DEADZONE_RANGE: (f32, f32) = (0.0, 0.2);
pub const WHEEL_LINEARITY_RANGE: (f32, f32) = (0.5, 2.0);

pub const DEV_MONEY_GRANT: i64 = 10000;

pub const CLOUD_WIPE_NOTE: &str = "Your cloud save is cleared as well, so this will not come back on your other devices.";

pub const RESET_WARNING: &str = "Start a brand new game. Your world, cars, parts, money and checkpoints are erased — on this device and, while you are signed in, in the cloud. This cannot be undone.";

#[derive(Clone, Debug)]
pub struct SettingsModel {
    pub master: f32,
    pub ffb: f32,
    pub ffb_damper: f32,
    pub ffb_rumble: f32,
    pub ffb_invert: bool,
    pub wheel_lock: f32,
    pub wheel_deadzone: f32,
    pub pedal_deadzone: f32,
    pub wheel_linearity: f32,
    pub music: f32,
    pub fps: i64,
    pub fullscreen: bool,
    pub can_fullscreen: bool,
    pub racing_line: bool,
    pub mirror: bool,
    pub steer_assist: bool,
    pub manual_gearbox: bool,
    pub camera: i64,
    pub scheme: i64,
    pub touch: bool,
    pub dev: bool,
    pub dev_weather: String,
    pub dev_status: String,
    pub dev_mode: bool,
    pub dev_teleport_anywhere: bool,
    pub account: AccountModel,
    pub binds: Vec<[String; 2]>,
    pub devices: Vec<DeviceReport>,
    pub capturing: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceReport {
    pub name: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountModel {
    pub signed_in: bool,
    pub label: String,
    pub status: String,
    pub conflict: bool,
    pub deleting: bool,
    pub needs_code: bool,
    pub email: String,
    pub code: String,
    pub message: String,
    pub busy: bool,
    pub wiping: bool,
}

impl Default for SettingsModel {
    fn default() -> Self {
        SettingsModel { ffb: 0.3464, ffb_damper: 0.35, ffb_rumble: 1.0, ffb_invert: true, wheel_lock: 1.0, wheel_deadzone: 0.0, pedal_deadzone: crate::input::wheel::DEFAULT_PEDAL_DEADZONE, wheel_linearity: 1.0, master: crate::audio::music_director::DEFAULT_MASTER_VOLUME as f32, music: crate::audio::music_director::DEFAULT_VOLUME as f32, fps: crate::shell::fps::UNCAPPED, fullscreen: false, can_fullscreen: false, racing_line: true, mirror: false, steer_assist: true, manual_gearbox: false, camera: 0, scheme: 1, touch: false, dev: false, dev_weather: "Auto".into(), dev_status: String::new(), dev_mode: false, dev_teleport_anywhere: false, account: AccountModel::default(), binds: vec![], devices: vec![], capturing: None }
    }
}

fn percent(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as i32)
}

pub fn build(tree: &mut Tree, which: SettingsPage, m: &SettingsModel) -> Page {
    let root = tree.add(None, Kind::Control);
    tree.full_rect(root);
    let dim = tree.add(Some(root), Kind::ColorRect);
    tree.full_rect(dim);
    tree.m(dim).color = theme::PANEL_DIM;
    let margin = tree.add(Some(root), Kind::Margin([24.0, 24.0, 24.0, theme::PAGE_BOTTOM_MARGIN]));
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
            let mut cats: Vec<(&str, &str)> = CATEGORIES.iter().copied().filter(|(k, _)| !(m.touch && *k == "controls")).collect();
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
        SettingsPage::Display => {
            heading(tree, page_box, "Display", None);
            let b = back_button(tree, page_box, "Frame rate  >");
            page.key(b, "frame_rate");
            order.push(vec![b]);
            if m.can_fullscreen {
                let b = back_button(tree, page_box, &format!("Fullscreen: {}", if m.fullscreen { "on" } else { "off" }));
                page.key(b, "fullscreen");
                order.push(vec![b]);
            }
            let b = back_button(tree, page_box, &format!("Racing line: {}", if m.racing_line { "on" } else { "off" }));
            page.key(b, "racing_line");
            order.push(vec![b]);
            let b = back_button(tree, page_box, &format!("Rear-view mirror: {}", if m.mirror { "on" } else { "off" }));
            page.key(b, "mirror");
            order.push(vec![b]);
            let b = back_button(tree, page_box, &format!("Steering assist: {}", if m.steer_assist { "on" } else { "off" }));
            page.key(b, "steer_assist");
            order.push(vec![b]);
        }
        SettingsPage::FrameRate => options(tree, &mut page, page_box, "Frame rate", "Limit the frame rate:", &FPS_OPTIONS, m.fps, &mut order, false),
        SettingsPage::Camera => options(tree, &mut page, page_box, "Camera", "Pick your camera angle:", &CAMERA_OPTIONS, m.camera, &mut order, false),
        SettingsPage::Schemes => options(tree, &mut page, page_box, "Mobile controls", "Pick a touch layout:", &SCHEME_OPTIONS, m.scheme, &mut order, true),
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
            heading(tree, page_box, "Controls", None);
            let b = back_button(tree, page_box, &format!("Gearbox: {}", if m.manual_gearbox { "manual" } else { "automatic" }));
            page.key(b, "manual_gearbox");
            order.push(vec![b]);
            for (key, name) in [("bindings", "Key bindings"), ("wheel", "Racing wheel"), ("devices", "Connected devices")] {
                let b = back_button(tree, page_box, &format!("{name}  >"));
                page.key(b, key);
                order.push(vec![b]);
            }
        }
        SettingsPage::Bindings => {
            heading(tree, page_box, "Key bindings", Some("Tap a binding, then press a key or button. Esc cancels."));
            let w = theme::px(60.0) as f32;
            let head = tree.add(Some(page_box), Kind::HBox { sep: 8.0 });
            let spacer = tree.add(Some(head), Kind::Control);
            tree.m(spacer).h_expand = true;
            for caption in ["Keyboard", "Controller"] {
                let l = tree.label(head, caption, Role::Ink);
                tree.m(l).min[0] = w;
                tree.m(l).h_expand = true;
                if let Kind::Label { center, .. } = &mut tree.m(l).kind {
                    *center = true;
                }
            }
            for (i, (action, name, binds)) in BINDINGS.into_iter().enumerate() {
                let row = tree.add(Some(page_box), Kind::HBox { sep: 8.0 });
                let l = tree.label(row, name, Role::Ink);
                tree.m(l).h_expand = true;
                tree.m(l).v_align = Align::Center;
                let mut ids = vec![];
                for (s, (slot, text)) in ["keyboard", "controller"].into_iter().zip(binds.split('|')).enumerate() {
                    let key = format!("{slot}:{action}");
                    let text = if m.capturing.as_deref() == Some(&key) { "Press a key..." } else { m.binds.get(i).map_or(text, |b| b[s].as_str()) };
                    let b = back_button(tree, row, text);
                    tree.m(b).min[0] = w;
                    tree.m(b).h_expand = true;
                    tree.m(b).wrap_text = true;
                    page.key(b, &key);
                    ids.push(b);
                }
                order.push(ids);
            }
            let b = back_button(tree, page_box, "Reset to defaults");
            page.key(b, "reset_bindings");
            order.push(vec![b]);
        }
        SettingsPage::Wheel => {
            heading(tree, page_box, "Racing wheel", Some("Plug the wheel in, then set it up. Everything else here can be changed any time."));
            let b = back_button(tree, page_box, "Set up racing wheel");
            page.key(b, "wheel_setup");
            order.push(vec![b]);
            let (s, _) = slider_row(tree, page_box, "Force feedback", m.ffb, 0.0, 1.0, 0.05, &percent(crate::persist::ffb_scale_of(m.ffb as f64) as f32), ("", ""));
            page.key(s, "ffb");
            order.push(vec![s]);
            let (s, _) = slider_row(tree, page_box, "Wheel damping", m.ffb_damper, 0.0, 1.0, 0.05, &percent(m.ffb_damper), ("", ""));
            page.key(s, "ffb_damper");
            order.push(vec![s]);
            let (s, _) = slider_row(tree, page_box, "Road feel", m.ffb_rumble, 0.0, 1.0, 0.05, &percent(m.ffb_rumble), ("", ""));
            page.key(s, "ffb_rumble");
            order.push(vec![s]);
            let b = back_button(tree, page_box, &format!("Invert force feedback: {}", if m.ffb_invert { "on" } else { "off" }));
            page.key(b, "ffb_invert");
            order.push(vec![b]);
            let (s, _) = slider_row(tree, page_box, "Steering range", m.wheel_lock, WHEEL_LOCK_RANGE.0, WHEEL_LOCK_RANGE.1, 0.05, &percent(m.wheel_lock), ("", ""));
            page.key(s, "wheel_lock");
            order.push(vec![s]);
            let (s, _) = slider_row(tree, page_box, "Pedal deadzone", m.pedal_deadzone, PEDAL_DEADZONE_RANGE.0, PEDAL_DEADZONE_RANGE.1, 0.01, &percent(m.pedal_deadzone), ("", ""));
            page.key(s, "pedal_deadzone");
            order.push(vec![s]);
            let (s, _) = slider_row(tree, page_box, "Steering response", m.wheel_linearity, WHEEL_LINEARITY_RANGE.0, WHEEL_LINEARITY_RANGE.1, 0.05, &format!("{:.2}", m.wheel_linearity), ("Sharper", "Softer"));
            page.key(s, "wheel_linearity");
            order.push(vec![s]);
        }
        SettingsPage::Devices => {
            heading(tree, page_box, "Connected devices", Some("Pick one to list every axis and button it has."));
            for (i, d) in m.devices.iter().enumerate() {
                let b = back_button(tree, page_box, &d.name);
                page.key(b, &format!("device:{i}"));
                order.push(vec![b]);
            }
            let b = back_button(tree, page_box, "Refresh");
            page.key(b, "refresh_devices");
            order.push(vec![b]);
        }
        SettingsPage::Device(i) => {
            let d = m.devices.get(i);
            heading(tree, page_box, d.map_or("Unplugged", |d| d.name.as_str()), None);
            for line in d.into_iter().flat_map(|d| &d.lines) {
                let b = back_button(tree, page_box, line);
                page.key(b, "info");
                order.push(vec![b]);
            }
        }
        SettingsPage::Dev => {
            let sub = if m.dev_status.is_empty() { "With Dev mode on, F jumps to the stage finish." } else { m.dev_status.as_str() };
            heading(tree, page_box, "Dev", Some(sub));
            let dev_mode = format!("Dev mode: {}", if m.dev_mode { "on" } else { "off" });
            let anywhere = format!("Teleport anywhere: {}", if m.dev_teleport_anywhere { "on" } else { "off" });
            for (key, text) in [
                ("dev_money", format!("Add {}", ui::number::money(DEV_MONEY_GRANT))),
                ("dev_level", "Level up".to_string()),
                ("dev_weather", format!("Weather: {}", m.dev_weather)),
                ("dev_mode", dev_mode),
                ("dev_teleport", anywhere),
            ] {
                let b = back_button(tree, page_box, &text);
                page.key(b, key);
                order.push(vec![b]);
            }
        }
        SettingsPage::Account => {
            account_page(tree, &mut page, page_box, &m.account, &mut order);
        }
    }
    let back = back_button(tree, col, "< Back");
    page.key(back, "back");
    page.back_key = Some("back".into());
    order.push(vec![back]);
    Nav::attach(tree, root, Opts { first, has_back: true, no_grab: false, order });
    page
}

fn field(tree: &mut Tree, page: &mut Page, parent: NodeId, key: &str, text: &str, order: &mut Vec<Vec<NodeId>>) {
    let f = tree.add(Some(parent), Kind::TextField { text: text.to_string() });
    tree.m(f).min = [0.0, theme::MENU_ROW_H as f32];
    page.key(f, key);
    order.push(vec![f]);
}

fn action(tree: &mut Tree, page: &mut Page, parent: NodeId, text: &str, key: &str, order: &mut Vec<Vec<NodeId>>) {
    let b = back_button(tree, parent, text);
    page.key(b, key);
    order.push(vec![b]);
}

fn account_page(tree: &mut Tree, page: &mut Page, parent: NodeId, a: &AccountModel, order: &mut Vec<Vec<NodeId>>) {
    if a.deleting {
        heading(tree, parent, "Delete account", Some("Your cloud save and sign-in are removed for good."));
        if a.needs_code {
            tree.label(parent, "Enter the code from the email we just sent.", Role::Dim);
        }
    } else if a.signed_in {
        heading(tree, parent, "Account", Some(&a.label));
    } else {
        heading(tree, parent, "Account", Some("Sign in to keep your progress in the cloud."));
    }
    if !a.status.is_empty() {
        tree.label(parent, &a.status, Role::Dim);
    }
    if !a.message.is_empty() {
        tree.label(parent, &a.message, Role::Ink);
    }
    if a.busy {
        tree.label(parent, "Working...", Role::Dim);
        return;
    }
    if a.deleting {
        if a.needs_code {
            field(tree, page, parent, "code", &a.code, order);
            action(tree, page, parent, "Delete account", "confirm_delete", order);
        }
        action(tree, page, parent, "Cancel", "cancel_delete", order);
    } else if a.signed_in {
        if a.conflict {
            action(tree, page, parent, "Resolve sync conflict", "conflict", order);
        }
        action(tree, page, parent, "Sync now", "sync", order);
        action(tree, page, parent, "Sign out", "sign_out", order);
        action(tree, page, parent, "Delete account", "delete", order);
    } else {
        field(tree, page, parent, "email", &a.email, order);
        action(tree, page, parent, "Email me a sign-in link", "send_link", order);
        field(tree, page, parent, "code", &a.code, order);
        action(tree, page, parent, "Sign in", "sign_in", order);
    }
}

fn heading(tree: &mut Tree, parent: NodeId, title: &str, sub: Option<&str>) {
    tree.label(parent, title, Role::Ink);
    if let Some(s) = sub {
        let l = tree.label(parent, s, Role::Ink);
        if let Kind::Label { wrap, .. } = &mut tree.m(l).kind {
            *wrap = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn options(tree: &mut Tree, page: &mut Page, parent: NodeId, title: &str, sub: &str, opts: &[(i64, &str, &str)], chosen: i64, order: &mut Vec<Vec<NodeId>>, diagrams: bool) {
    heading(tree, parent, title, Some(sub));
    for (value, name, desc) in opts {
        let row = tree.add(Some(parent), Kind::Control);
        tree.m(row).min[1] = theme::px(if diagrams { 92.0 } else { 64.0 }) as f32;
        let b = tree.add(Some(row), Kind::Button { text: String::new(), disabled: false, mult: theme::BODY });
        tree.full_rect(b);
        if *value == chosen {
            tree.m(b).style = Some(theme::mark_selected(true).0);
        }
        for (i, (t, role)) in [(name, Role::Ink), (desc, Role::Ink)].into_iter().enumerate() {
            let l = tree.label(row, t, role);
            let (x, y) = if diagrams { (DIAGRAM_W as f32 + 24.0, 75.0 + 25.0 * i as f32) } else { (12.0, 8.0 + 24.0 * i as f32) };
            tree.m(l).anchors = [0.0, 0.0, 1.0, 0.0];
            tree.m(l).offsets = [x, y, -12.0, y];
            tree.m(l).h_align = Align::Fill;
        }
        if diagrams {
            scheme_diagram(tree, row, *value);
        }
        page.key(b, &format!("option:{value}"));
        order.push(vec![b]);
    }
}

const DIAGRAM_W: i32 = 317;
const DIAGRAM_H: i32 = 180;

fn scheme_diagram(tree: &mut Tree, row: NodeId, scheme: i64) {
    let (w, h) = (DIAGRAM_W as f32, DIAGRAM_H as f32);
    let root = tree.add(Some(row), Kind::Control);
    tree.m(root).anchors = [0.0; 4];
    tree.m(root).offsets = [10.0, 8.0, 10.0 + w, 8.0 + h];
    let rect = |tree: &mut Tree, x: f32, y: f32, rw: f32, rh: f32, c: theme::Color| {
        let id = tree.add(Some(root), Kind::ColorRect);
        tree.m(id).anchors = [0.0; 4];
        tree.m(id).offsets = [x.round(), y.round(), (x + rw).round(), (y + rh).round()];
        tree.m(id).color = c;
        id
    };
    let text = |tree: &mut Tree, cx: f32, cy: f32, t: &str, c: theme::Color, mult: u32| {
        let id = tree.label(root, t, Role::Ink);
        let fs = (theme::FONT_SIZE as u32 * mult) as f32;
        if let Kind::Label { mult: m, center, .. } = &mut tree.m(id).kind {
            *m = mult;
            *center = true;
        }
        tree.m(id).color = c;
        tree.m(id).anchors = [0.0; 4];
        let (x, y) = (cx.round(), (cy - fs * 0.5).round());
        tree.m(id).offsets = [x - 100.0, y, x + 100.0, y + fs];
    };
    let boxed = |tree: &mut Tree, x: f32, y: f32, bw: f32, bh: f32, c: theme::Color, t: &str| {
        rect(tree, x - 1.0, y - 1.0, bw + 2.0, bh + 2.0, BORDER);
        rect(tree, x, y, bw, bh, c);
        text(tree, x + bw * 0.5, y + bh * 0.5, t, [1.0, 1.0, 1.0, 0.92], 1);
    };
    const BORDER: theme::Color = [0.5, 0.52, 0.55, 1.0];
    const STEER: theme::Color = [0.57, 0.68, 0.92, 1.0];
    const SHADE: theme::Color = [0.185, 0.225, 0.29, 1.0];
    let gas = [0.39, 0.78, 0.34, 1.0];
    let brake = [0.8, 0.26, 0.19, 1.0];
    rect(tree, 0.0, 0.0, w, h, BORDER);
    rect(tree, 2.0, 2.0, w - 4.0, h - 4.0, [0.09, 0.11, 0.15, 1.0]);
    let m = w * 0.05;
    let (pw, ph) = (w * 0.18, h * 0.22);
    let px = w - m - pw;
    let brake_y = h - m - ph;
    let gas_y = brake_y - h * 0.06 - ph;
    let slider = matches!(scheme, 0 | 2);
    let buttons = matches!(scheme, 1 | 3);
    let auto = matches!(scheme, 2 | 3 | 4);
    if slider {
        let (sw, sh) = (w * 0.42, h * 0.14);
        rect(tree, m, h - m - sh, sw, sh, SHADE);
        rect(tree, m + sw * 0.5 - sh * 0.5, h - m - sh, sh, sh, STEER);
    }
    if buttons {
        let (bw, bh, gap) = (w * 0.15, h * 0.22, w * 0.025);
        boxed(tree, m, h - m - bh, bw, bh, STEER, "<");
        boxed(tree, m + bw + gap, h - m - bh, bw, bh, STEER, ">");
    }
    if matches!(scheme, 0 | 1 | 5) {
        boxed(tree, px, gas_y, pw, ph, gas, "GAS");
    }
    if matches!(scheme, 0 | 1 | 2 | 3 | 5) {
        boxed(tree, px, brake_y, pw, ph, brake, "BRK");
    }
    if auto && scheme != 4 {
        text(tree, h * 0.95, h * 0.12, "AUTO GAS", theme::GREEN, 1);
    }
    if scheme == 4 {
        let top = h * 0.18;
        rect(tree, 2.0, top, w * 0.5 - 2.0, h - top - 2.0, SHADE);
        rect(tree, w * 0.5, top, w * 0.5 - 2.0, h - top - 2.0, SHADE);
        rect(tree, w * 0.5, top, 1.0, h - top - 2.0, BORDER);
        text(tree, w * 0.25, top + (h - top) * 0.5, "<", STEER, 2);
        text(tree, w * 0.75, top + (h - top) * 0.5, ">", STEER, 2);
        text(tree, w * 0.5, h * 0.12, "BOTH = BRAKE", theme::RED, 1);
        text(tree, h * 0.95, h * 0.12 + 0.0, "AUTO GAS", theme::GREEN, 1);
    }
    if scheme == 5 {
        rect(tree, w * 0.14, h * 0.33, w * 0.26, h * 0.44, SHADE);
        text(tree, w * 0.27, h * 0.2, "< >", STEER, 1);
        text(tree, w * 0.27, h * 0.9, "TILT", [1.0, 1.0, 1.0, 0.92], 1);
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
pub fn build_account(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Account, &SettingsModel::default()).root
}
pub fn build_reset(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Reset, &SettingsModel::default()).root
}
pub fn build_controls(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Controls, &SettingsModel::default()).root
}
pub fn build_bindings(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Bindings, &SettingsModel::default()).root
}
pub fn build_wheel(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Wheel, &SettingsModel::default()).root
}
pub fn build_devices(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Devices, &SettingsModel::default()).root
}
pub fn build_device(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Device(0), &SettingsModel::default()).root
}
pub fn build_dev(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Dev, &SettingsModel::default()).root
}
