//! The settings menu: the category list and its sub-pages, plus its back-stepping state.

use super::common::{back_button, bar_button, cover_button, frame, row_panel, row_room, wrapped, Entry, Page, Rows, PANEL_GAP, ROW_PAD};
use crate::camera::manager::MODES;
use crate::world_systems::run::game::{RacingLine, RACING_LINES};
use ui::layout::{Align, Kind};
use ui::nav::{Nav, Opts};
use ui::theme::{self, BoxStyle, Role};
use ui::{NodeId, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKey {
    Email,
    Code,
}

impl TextKey {
    pub fn of(key: &str) -> Option<TextKey> {
        [TextKey::Email, TextKey::Code].into_iter().find(|k| k.key() == key)
    }

    pub fn key(self) -> &'static str {
        match self {
            TextKey::Email => "email",
            TextKey::Code => "code",
        }
    }

    fn title(self) -> &'static str {
        match self {
            TextKey::Email => "Email",
            TextKey::Code => "Sign-in code",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            TextKey::Email => "Your email address",
            TextKey::Code => "Code from the email",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    List,
    Audio,
    Display,
    FrameRate,
    Camera,
    RacingLine,
    Controls,
    Bindings,
    Wheel,
    Devices,
    Device(usize),
    Schemes,
    Account,
    Text(TextKey),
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

    pub fn go_back(&mut self, touch: bool) -> bool {
        let stepped = self.page != SettingsPage::List;
        self.page = match self.page {
            SettingsPage::Device(_) => SettingsPage::Devices,
            SettingsPage::Bindings | SettingsPage::Wheel | SettingsPage::Devices => SettingsPage::Controls,
            SettingsPage::Schemes if !touch => SettingsPage::Controls,
            SettingsPage::FrameRate | SettingsPage::Camera | SettingsPage::RacingLine => SettingsPage::Display,
            SettingsPage::Reset | SettingsPage::Text(_) => SettingsPage::Account,
            _ => SettingsPage::List,
        };
        stepped
    }

    pub fn open(&mut self, key: &str) -> bool {
        let to = PAGES.iter().find(|p| p.0 == key);
        self.page = to.map_or(self.page, |p| p.1);
        to.is_some()
    }

    pub fn key(&self) -> String {
        match self.page {
            SettingsPage::Device(i) => format!("device:{i}"),
            SettingsPage::Text(k) => k.key().into(),
            page => PAGES.iter().find(|p| p.1 == page).map_or("", |p| p.0).into(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings::new()
    }
}

const PAGES: [(&str, SettingsPage); 13] = [
    ("audio", SettingsPage::Audio),
    ("display", SettingsPage::Display),
    ("frame_rate", SettingsPage::FrameRate),
    ("camera", SettingsPage::Camera),
    ("racing_line", SettingsPage::RacingLine),
    ("controls", SettingsPage::Controls),
    ("bindings", SettingsPage::Bindings),
    ("wheel", SettingsPage::Wheel),
    ("devices", SettingsPage::Devices),
    ("schemes", SettingsPage::Schemes),
    ("account", SettingsPage::Account),
    ("reset", SettingsPage::Reset),
    ("dev", SettingsPage::Dev),
];

const SCHEMES_ROW: (&str, &str) = ("schemes", "Mobile controls");

pub const FPS_OPTIONS: [(i64, &str, &str); 4] = [
    (crate::shell::fps::AUTO, "Auto", "Matches your monitor's refresh rate."),
    (30, "30 FPS", "Battery-friendly; easiest on phones."),
    (60, "60 FPS", ""),
    (crate::shell::fps::UNCAPPED, "Uncapped", ""),
];

pub const SCHEME_OPTIONS: [(i64, &str, &str); 6] = [
    (1, "Steer buttons + Gas/Brake", ""),
    (0, "Slider + Gas/Brake", ""),
    (2, "Slider + Brake (auto gas)", ""),
    (3, "Steer buttons + Brake (auto gas)", ""),
    (4, "Simple Left / Right (auto gas)", "Tap the left/right side to steer; both = brake; auto throttle."),
    (5, "Tilt steering + Gas/Brake", ""),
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
    pub pedal_deadzone: f32,
    pub wheel_linearity: f32,
    pub music: f32,
    pub effects: f32,
    pub engine: f32,
    pub fps: i64,
    pub fullscreen: bool,
    pub can_fullscreen: bool,
    pub can_landscape: bool,
    pub racing_line: i64,
    pub mirror: bool,
    pub trap_flash: bool,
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

impl AccountModel {
    fn text(&self, k: TextKey) -> &str {
        match k {
            TextKey::Email => &self.email,
            TextKey::Code => &self.code,
        }
    }

    pub fn text_mut(&mut self, k: TextKey) -> &mut String {
        match k {
            TextKey::Email => &mut self.email,
            TextKey::Code => &mut self.code,
        }
    }
}

impl Default for SettingsModel {
    fn default() -> Self {
        SettingsModel { ffb: 0.3464, ffb_damper: 0.35, ffb_rumble: 1.0, ffb_invert: true, wheel_lock: 1.0, pedal_deadzone: crate::input::wheel::DEFAULT_PEDAL_DEADZONE, wheel_linearity: 1.0, master: crate::audio::music_director::DEFAULT_MASTER_VOLUME as f32, music: crate::audio::music_director::DEFAULT_VOLUME as f32, effects: crate::audio::DEFAULT_EFFECTS_VOLUME as f32, engine: crate::audio::DEFAULT_ENGINE_VOLUME as f32, fps: crate::shell::fps::UNCAPPED, fullscreen: false, can_fullscreen: false, can_landscape: false, racing_line: RacingLine::Full as i64, mirror: false, trap_flash: true, steer_assist: true, manual_gearbox: false, camera: 0, scheme: 1, touch: false, dev: false, dev_weather: "Auto".into(), dev_status: String::new(), dev_mode: false, dev_teleport_anywhere: false, account: AccountModel::default(), binds: vec![], devices: vec![], capturing: None }
    }
}

fn percent(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as i32)
}

fn on_off(on: bool) -> (&'static str, Role) {
    if on { ("On", Role::Green) } else { ("Off", Role::Muted) }
}

fn toggle(key: &str, name: &str, on: bool) -> Entry {
    let (shown, role) = on_off(on);
    Entry::new(key, name).value(shown, role)
}

pub fn build(tree: &mut Tree, which: SettingsPage, m: &SettingsModel) -> Page {
    if let SettingsPage::Text(k) = which {
        return text_page(tree, k, m.account.text(k));
    }
    let device = |i: usize| m.devices.get(i).map_or("Unplugged".to_string(), |d| d.name.clone());
    let note = match which {
        SettingsPage::List | SettingsPage::Text(_) => String::new(),
        SettingsPage::Audio => "Audio".into(),
        SettingsPage::Display => "Display".into(),
        SettingsPage::FrameRate => "Frame rate: pick a limit".into(),
        SettingsPage::Camera => "Camera: pick your angle".into(),
        SettingsPage::RacingLine => "Racing line: pick what it shows".into(),
        SettingsPage::Schemes => "Mobile controls: pick a touch layout".into(),
        SettingsPage::Reset => "Reset progress".into(),
        SettingsPage::Controls => "Controls".into(),
        SettingsPage::Bindings => match m.capturing.as_deref() {
            None => "Key bindings: tap one, then press a key or button".into(),
            Some(k) if k.starts_with("keyboard:") => "Key bindings: press a key. Esc or B / Circle cancels.".into(),
            Some(_) => "Key bindings: press a button or stick. Esc cancels.".into(),
        },
        SettingsPage::Wheel => "Racing wheel: plug it in, then set it up".into(),
        SettingsPage::Devices => "Connected devices: pick one to list every axis and button it has".into(),
        SettingsPage::Device(i) => device(i),
        SettingsPage::Dev => if m.dev_status.is_empty() { "Dev: with Dev mode on, F jumps to the stage finish".into() } else { m.dev_status.clone() },
        SettingsPage::Account => account_note(&m.account),
    };
    let mut r = Rows::new(tree, "Settings", &note);
    let mut first = None;
    match which {
        SettingsPage::Text(_) => {}
        SettingsPage::List => {
            let controls = if m.touch { SCHEMES_ROW } else { ("controls", "Controls") };
            for (key, name) in [("audio", "Audio"), ("display", "Display"), controls, ("account", "Account and progress")].into_iter().chain(m.dev.then_some(("dev", "Dev"))) {
                r.row(Entry::new(key, name).opens());
            }
        }
        SettingsPage::Audio => {
            for (key, name, v) in [("master", "Master", m.master), ("music", "Music", m.music), ("engine", "Engine", m.engine), ("effects", "Effects", m.effects)] {
                r.slider(key, name, v, (0.0, 1.0), 0.05, &percent(v), ("", ""));
            }
            r.row(Entry::new("reset_audio", "Reset to defaults"));
        }
        SettingsPage::Display => {
            let fps = FPS_OPTIONS.iter().find(|o| o.0 == m.fps).map_or("", |o| o.1);
            r.row(Entry::new("frame_rate", "Frame rate").value(fps, Role::Ink).opens());
            let camera = MODES.iter().find(|o| o.0 as i64 == m.camera).map_or("", |o| o.1);
            r.row(Entry::new("camera", "Camera").value(camera, Role::Ink).opens());
            if m.can_fullscreen {
                r.row(toggle("fullscreen", "Fullscreen", m.fullscreen));
            }
            if m.can_landscape {
                r.row(Entry::new("landscape", "Rotate to landscape"));
            }
            let line = RACING_LINES.iter().find(|o| o.0 as i64 == m.racing_line).map_or("", |o| o.1);
            r.row(Entry::new("racing_line", "Racing line").value(line, Role::Ink).opens());
            r.row(toggle("mirror", "Rear-view mirror", m.mirror));
            r.row(toggle("trap_flash", "Speed camera flash", m.trap_flash));
            r.row(toggle("steer_assist", "Steering assist", m.steer_assist));
        }
        SettingsPage::FrameRate => first = options(&mut r, &FPS_OPTIONS, m.fps, false),
        SettingsPage::Camera => first = options(&mut r, &MODES.map(|(mode, name, desc)| (mode as i64, name, desc)), m.camera, false),
        SettingsPage::RacingLine => first = options(&mut r, &RACING_LINES.map(|(line, name)| (line as i64, name, "")), m.racing_line, false),
        SettingsPage::Schemes => first = options(&mut r, &SCHEME_OPTIONS, m.scheme, true),
        SettingsPage::Reset => {
            r.text(RESET_WARNING, Role::Ink);
            r.row(Entry::new("wipe", "Wipe all progress").danger());
        }
        SettingsPage::Controls => {
            r.row(Entry::new("manual_gearbox", "Gearbox").value(if m.manual_gearbox { "Manual" } else { "Automatic" }, Role::Gold));
            for (key, name) in [("bindings", "Key bindings"), ("wheel", "Racing wheel"), ("devices", "Connected devices"), SCHEMES_ROW] {
                r.row(Entry::new(key, name).opens());
            }
        }
        SettingsPage::Bindings => bindings(&mut r, m),
        SettingsPage::Wheel => {
            r.row(Entry::new("wheel_setup", "Set up racing wheel"));
            r.slider("ffb", "Force feedback", m.ffb, (0.0, 1.0), 0.05, &percent(crate::persist::ffb_scale_of(m.ffb as f64) as f32), ("", ""));
            r.slider("ffb_damper", "Wheel damping", m.ffb_damper, (0.0, 1.0), 0.05, &percent(m.ffb_damper), ("", ""));
            r.slider("ffb_rumble", "Road feel", m.ffb_rumble, (0.0, 1.0), 0.05, &percent(m.ffb_rumble), ("", ""));
            r.row(toggle("ffb_invert", "Invert force feedback", m.ffb_invert));
            r.slider("wheel_lock", "Steering range", m.wheel_lock, WHEEL_LOCK_RANGE, 0.05, &percent(m.wheel_lock), ("", ""));
            r.slider("pedal_deadzone", "Pedal deadzone", m.pedal_deadzone, PEDAL_DEADZONE_RANGE, 0.01, &percent(m.pedal_deadzone), ("", ""));
            r.slider("wheel_linearity", "Steering response", m.wheel_linearity, WHEEL_LINEARITY_RANGE, 0.05, &format!("{:.2}", m.wheel_linearity), ("Sharper", "Softer"));
        }
        SettingsPage::Devices => {
            for (i, d) in m.devices.iter().enumerate() {
                r.row(Entry::new(&format!("device:{i}"), &d.name).opens());
            }
            r.row(Entry::new("refresh_devices", "Refresh"));
        }
        SettingsPage::Device(i) => {
            for line in m.devices.get(i).into_iter().flat_map(|d| &d.lines) {
                r.row(Entry::new("info", line));
            }
        }
        SettingsPage::Dev => {
            r.row(Entry::new("dev_money", &format!("Add {}", ui::number::money(DEV_MONEY_GRANT))));
            r.row(Entry::new("dev_weather", "Weather").value(&m.dev_weather, Role::Gold));
            r.row(toggle("dev_mode", "Dev mode", m.dev_mode));
            r.row(toggle("dev_teleport", "Teleport anywhere", m.dev_teleport_anywhere));
        }
        SettingsPage::Account => {
            account_page(&mut r, &m.account);
            if !m.account.deleting {
                r.row(Entry::new("reset", "Reset progress").opens());
            }
        }
    }
    r.finish(first)
}

fn third(tree: &mut Tree, row: NodeId) -> NodeId {
    let cell = tree.add(Some(row), Kind::Margin([0.0; 4]));
    tree.m(cell).h_expand = true;
    cell
}

fn bindings(r: &mut Rows, m: &SettingsModel) {
    let narrow = r.tree.narrow;
    let head = r.tree.add(Some(r.list), Kind::HBox { sep: PANEL_GAP });
    if !narrow {
        third(r.tree, head);
    }
    for caption in ["Keyboard", "Controller"] {
        let cell = third(r.tree, head);
        let t = r.tree.add(Some(cell), Kind::Tag { text: theme::caps(caption) });
        r.tree.m(t).h_align = Align::Begin;
    }
    for (i, (action, name, binds)) in BINDINGS.into_iter().enumerate() {
        if narrow {
            r.tree.label(r.list, name, Role::Ink);
        }
        let row = r.tree.add(Some(r.list), Kind::HBox { sep: PANEL_GAP });
        if !narrow {
            let panel = row_panel(r.tree, row);
            r.tree.m(panel).h_expand = true;
            let room = row_room(r.tree, panel, ROW_PAD);
            let l = r.tree.label(room, name, Role::Ink);
            wrapped(r.tree, l);
            r.tree.m(l).v_align = Align::Center;
        }
        let mut ids = vec![];
        for (s, (slot, text)) in ["keyboard", "controller"].into_iter().zip(binds.split('|')).enumerate() {
            let key = format!("{slot}:{action}");
            let text = if m.capturing.as_deref() == Some(&key) { ["Press a key...", "Press a button or stick..."][s] } else { m.binds.get(i).map_or(text, |b| b[s].as_str()) };
            let b = back_button(r.tree, row, text);
            r.tree.m(b).h_expand = true;
            r.tree.m(b).wrap_text = true;
            r.page.key(b, &key);
            ids.push(b);
        }
        r.stops(ids);
    }
    r.row(Entry::new("reset_bindings", "Reset to defaults"));
}

fn text_field(tree: &mut Tree, parent: NodeId, k: TextKey, text: &str) -> NodeId {
    let f = tree.add(Some(parent), Kind::TextField { text: text.to_string(), hint: k.hint() });
    tree.m(f).min = [0.0, theme::MENU_ROW_H as f32];
    f
}

fn field(r: &mut Rows, k: TextKey, a: &AccountModel) {
    let f = text_field(r.tree, r.list, k, a.text(k));
    r.page.key(f, k.key());
    r.stops(vec![f]);
}

fn text_page(tree: &mut Tree, k: TextKey, text: &str) -> Page {
    let frame = frame(tree, k.title(), &[], None, true);
    let content = frame.content(tree);
    let mut page = Page::new(frame.root);
    let narrow = tree.narrow;
    let held = if narrow { tree.add(Some(content), Kind::VBox { sep: PANEL_GAP }) } else { content };
    let line = tree.add(Some(held), Kind::HBox { sep: PANEL_GAP });
    let f = text_field(tree, line, k, text);
    tree.m(f).h_expand = true;
    page.key(f, k.key());
    let under = if narrow { tree.add(Some(held), Kind::HBox { sep: PANEL_GAP }) } else { line };
    let buttons = [Entry::new("back", "Cancel"), Entry::new("done", "Done").main()].map(|e| bar_button(tree, &mut page, under, &e));
    if narrow {
        for b in buttons {
            tree.m(b).min[0] = 0.0;
            tree.m(b).h_expand = true;
        }
    }
    page.back_key = Some("back".into());
    let order = if narrow { vec![vec![f], buttons.to_vec()] } else { vec![vec![f, buttons[0], buttons[1]]] };
    Nav::attach(tree, page.root, Opts { first: Some(f), has_back: true, order, ..Default::default() });
    page
}

fn account_note(a: &AccountModel) -> String {
    if a.deleting {
        "Delete account: your cloud save and sign-in are removed for good".into()
    } else if a.signed_in {
        format!("Account: {}", a.label)
    } else {
        "Account: sign in to keep your progress in the cloud".into()
    }
}

fn account_page(r: &mut Rows, a: &AccountModel) {
    if a.deleting && a.needs_code {
        r.text("Enter the code from the email we just sent.", Role::Dim);
    }
    for (text, role) in [(&a.status, Role::Dim), (&a.message, Role::Ink)] {
        if !text.is_empty() {
            r.text(text, role);
        }
    }
    if a.busy {
        r.text("Working...", Role::Dim);
        return;
    }
    if a.deleting {
        if a.needs_code {
            field(r, TextKey::Code, a);
            r.row(Entry::new("confirm_delete", "Delete account").danger());
        }
        r.row(Entry::new("cancel_delete", "Cancel"));
    } else if a.signed_in {
        if a.conflict {
            r.row(Entry::new("conflict", "Resolve sync conflict"));
        }
        r.row(Entry::new("sync", "Sync now"));
        r.row(Entry::new("sign_out", "Sign out"));
        r.row(Entry::new("delete", "Delete account").danger());
    } else {
        field(r, TextKey::Email, a);
        r.row(Entry::new("send_link", "Email me a sign-in link"));
        field(r, TextKey::Code, a);
        r.row(Entry::new("sign_in", "Sign in"));
    }
}

const TALL_ROW_PAD: f32 = 16.0;
const TALL_ROW_STACK_BELOW: f32 = 520.0;

fn options(r: &mut Rows, opts: &[(i64, &str, &str)], chosen: i64, diagrams: bool) -> Option<NodeId> {
    let mut first = None;
    for (value, name, desc) in opts {
        let panel = row_panel(r.tree, r.list);
        let room = row_room(r.tree, panel, TALL_ROW_PAD);
        let line = r.tree.add(Some(room), Kind::Split { sep: 2.0 * PANEL_GAP, stack_below: if diagrams { TALL_ROW_STACK_BELOW } else { 0.0 } });
        if diagrams {
            scheme_diagram(r.tree, line, *value);
        }
        let words = r.tree.add(Some(line), Kind::VBox { sep: 10.0 });
        r.tree.m(words).h_expand = true;
        r.tree.m(words).v_align = Align::Center;
        for (text, role) in [(name, if *value == chosen { Role::Green } else { Role::Ink }), (desc, Role::Muted)].into_iter().filter(|(text, _)| !text.is_empty()) {
            let l = r.tree.label(words, text, role);
            wrapped(r.tree, l);
        }
        let b = cover_button(r.tree, &mut r.page, panel, &Entry::new(&format!("option:{value}"), name));
        r.stops(vec![b]);
        if *value == chosen {
            first = Some(b);
        }
    }
    first
}

const DIAGRAM: [f32; 2] = [220.0, 124.0];

fn scheme_diagram(tree: &mut Tree, line: NodeId, scheme: i64) {
    let phone = tree.add(Some(line), Kind::Panel);
    tree.m(phone).min = DIAGRAM;
    tree.m(phone).h_align = Align::Begin;
    tree.m(phone).v_align = Align::Center;
    tree.m(phone).style = Some(BoxStyle { bg: theme::BLACK, outline: Some(theme::MUTED), ..BoxStyle::EMPTY });
    let root = tree.add(Some(phone), Kind::Control);
    let at = |tree: &mut Tree, kind: Kind, r: [f32; 4]| {
        let id = tree.add(Some(root), kind);
        tree.m(id).anchors = [0.0; 4];
        tree.m(id).offsets = [r[0], r[1], r[0] + r[2], r[1] + r[3]];
        id
    };
    let panel = |tree: &mut Tree, r: [f32; 4], style: BoxStyle, c: theme::Color, t: &str| {
        let id = at(tree, Kind::Panel, r);
        tree.m(id).style = Some(style);
        let l = super::common::centred_label(tree, id, t, Role::Ink, false);
        tree.m(l).v_align = Align::Center;
        tree.m(l).color = c;
    };
    let boxed = |tree: &mut Tree, r: [f32; 4], c: theme::Color, t: &str| panel(tree, r, BoxStyle { bg: theme::BLACK, outline: Some(c), ..BoxStyle::EMPTY }, c, t);
    let caption = |tree: &mut Tree, r: [f32; 4], c: theme::Color, t: &str| panel(tree, r, BoxStyle::EMPTY, c, t);
    let w = DIAGRAM[0];
    if matches!(scheme, 0 | 2) {
        boxed(tree, [8.0, 96.0, 92.0, 20.0], theme::MUTED, "");
        let thumb = at(tree, Kind::ColorRect, [44.0, 96.0, 20.0, 20.0]);
        tree.m(thumb).color = theme::INK;
    }
    if matches!(scheme, 1 | 3) {
        boxed(tree, [8.0, 88.0, 32.0, 28.0], theme::INK, "<");
        boxed(tree, [46.0, 88.0, 32.0, 28.0], theme::INK, ">");
    }
    if matches!(scheme, 0 | 1 | 5) {
        boxed(tree, [160.0, 54.0, 52.0, 28.0], theme::GREEN, "GAS");
    }
    if scheme != 4 {
        boxed(tree, [160.0, 88.0, 52.0, 28.0], theme::RED, "BRK");
    }
    if matches!(scheme, 2 | 3) {
        caption(tree, [0.0, 8.0, w, 26.0], theme::GREEN, "AUTO GAS");
    }
    if scheme == 4 {
        boxed(tree, [8.0, 32.0, 98.0, 84.0], theme::INK, "<");
        boxed(tree, [114.0, 32.0, 98.0, 84.0], theme::INK, ">");
        caption(tree, [0.0, 4.0, w, 26.0], theme::RED, "BOTH = BRAKE");
    }
    if scheme == 5 {
        boxed(tree, [30.0, 44.0, 74.0, 44.0], theme::INK, "TILT");
        caption(tree, [8.0, 44.0, 20.0, 44.0], theme::MUTED, "<");
        caption(tree, [106.0, 44.0, 20.0, 44.0], theme::MUTED, ">");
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
pub fn build_racing_line(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::RacingLine, &SettingsModel::default()).root
}
pub fn build_schemes(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Schemes, &SettingsModel::default()).root
}
pub fn build_account(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Account, &SettingsModel::default()).root
}
pub fn build_text(tree: &mut Tree) -> NodeId {
    build(tree, SettingsPage::Text(TextKey::Email), &SettingsModel::default()).root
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
