//! The menu controller: which page is up (pause, settings, garage, tune, a popup over any), and what each press on it does.

use super::common::{Glide, Intent, Page};
use super::confirm::{self, Action as PopupAction, ConfirmSpec};
use super::pause::{self, Pause, PauseEffect, PauseModel};
use crate::cloud::busy::Busy;
use crate::input::actions::Ev;
use crate::input::bindings::describe;
use crate::input::remap::{bindings_from_json, bindings_to_json, Remap, REBINDABLE, SLOT_CONTROLLER, SLOT_KEYBOARD};
use serde_json::Value;
use super::account::{self, Cmd, Driver};
use super::conflict;
use super::settings::{self, AccountModel, Settings, SettingsModel, SettingsPage};
use super::wreck;
use ui::layout::{Kind, NodeId};
use ui::nav::{self, Action, Nav};
use ui::Tree;

/// What the host must apply after a press; the menus own their own state, the game owns the rest.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    ResetToRoad,
    Respawn,
    Master(f32),
    Music(f32),
    Fps(i64),
    Fullscreen(bool),
    RacingLine(bool),
    SteerAssist(bool),
    Camera(i64),
    Scheme(i64),
    WipeProgress,
    Bindings(Value),
    PhotoMode,
    DevMoney,
    /// A weather id to force, or "" to follow the level's own draw.
    DevMode(bool),
    DevWeather(String),
    /// A card on a rally-run screen; the game moves the run on.
    RunKey(String),
    /// The pause menu's Quit run.
    QuitRun,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Pause,
    Settings,
    Wreck,
    Run,
}

const WHEEL_STEP: f32 = 60.0;
const SCROLL_DRAG_THRESHOLD: f32 = 8.0;

/// A finger dragging a settings list up or down; `moved` once it passed the tap threshold.
struct ScrollDrag {
    node: NodeId,
    start: f32,
    from: f32,
    moved: bool,
}

struct Drag {
    start: [f32; 2],
    row_x: f32,
    moved: bool,
}

/// How fast the skill tree map catches up with the cursor (per second, exponential).
const PAN_FOLLOW: f32 = 12.0;

/// The skill tree map's pan: where it is (kept over a rebuild after a purchase), whether it follows the cursor, and a drag.
#[derive(Default)]
struct Pan {
    at: Option<[f32; 2]>,
    /// Glide to the cursor's tile (off while the player has dragged the map away, on again when the cursor moves).
    follow: bool,
    /// Jump straight there the next frame (a page just opened).
    snap: bool,
    drag: Option<PanDrag>,
}

struct PanDrag {
    start: [f32; 2],
    from: [f32; 2],
    moved: bool,
}

pub struct Menus {
    pub tree: Tree,
    pub page: Option<Page>,
    pub pause: Pause,
    /// The pause menu's own rows for what is on (a run, free roam); the host sets it before opening the menu.
    pub pause_model: PauseModel,
    /// The teleport map's view and cursor while that page is up.
    pub teleport: Option<super::teleport::MapView>,
    pub settings: Settings,
    pub model: SettingsModel,
    pub glide: Option<Glide>,
    pub account: Driver,
    pub remap: Remap,
    run_page: Option<super::run::RunPage>,
    settings_from_run: bool,
    weathers: Vec<String>,
    capture: Option<(usize, usize)>,
    busy: Option<Busy>,
    busy_until: f64,
    popup: Option<(Page, ConfirmSpec)>,
    view: View,
    drag: Option<Drag>,
    scroll: Option<ScrollDrag>,
    pressed: Option<NodeId>,
    pan: Pan,
}

impl Default for Menus {
    fn default() -> Self {
        let mut pause = Pause::default();
        pause.set_armed(true);
        let mut m = Menus { pause_model: PauseModel::run(), teleport: None, run_page: None, settings_from_run: false, remap: Remap::default(), weathers: vec![], capture: None, busy: None, busy_until: 0.0, tree: Tree::new(), page: None, pause, settings: Settings::new(), model: SettingsModel::default(), glide: None, account: Driver::default(), popup: None, view: View::Pause, drag: None, scroll: None, pressed: None, pan: Pan::default() };
        m.refresh_binds();
        m
    }
}

/// Whether a text field's caret is in the lit half of its blink.
pub fn caret_visible(seconds: f64) -> bool {
    (seconds / 0.65) as u64 % 2 == 0
}

/// The wipe confirmation's body; the cloud line only when a cloud copy will also go.
pub fn wipe_body(signed_in: bool) -> String {
    if signed_in { format!("{}\n\n{}", settings::RESET_WARNING, settings::CLOUD_WIPE_NOTE) } else { settings::RESET_WARNING.into() }
}

fn notice(body: &str) -> ConfirmSpec {
    ConfirmSpec { title: "Not available yet".into(), body: body.into(), actions: vec![PopupAction::new("OK", "ok")], default_index: 0, back_index: 0 }
}

impl Menus {
    pub fn is_open(&self) -> bool {
        self.pause.open
    }

    pub fn open(&mut self) {
        self.open_at("Resume");
    }

    /// Opens the pause menu with the cursor on card `card`.
    pub fn open_at(&mut self, card: &str) {
        if self.pause.open_menu() == PauseEffect::Open {
            self.pause.return_card = card.into();
            self.view = View::Pause;
            self.popup = None;
            self.show(None);
        }
    }

    pub fn close(&mut self) {
        self.teleport = None;
        self.pause.resume();
        self.popup = None;
        self.page = None;
        self.glide = None;
        self.drag = None;
        self.tree = Tree::new();
    }

    /// The page that takes presses: the popup if one is up, else the main page.
    fn top(&self) -> Option<&Page> {
        self.popup.as_ref().map(|p| &p.0).or(self.page.as_ref())
    }

    /// Rebuilds the tree for the current view; the cursor lands on `focus` (a page key) when it still exists.
    fn show(&mut self, focus: Option<&str>) {
        self.tree = Tree::new();
        self.glide = None;
        self.drag = None;
        self.scroll = None;
        self.pressed = None;
        let page = match self.view {
            View::Pause => pause::build(&mut self.tree, &self.pause_model, &self.pause.return_card),
            View::Settings => settings::build(&mut self.tree, self.settings.page, &self.model),
            View::Wreck => wreck::build(&mut self.tree),
            View::Run => match &self.run_page {
                Some(p) => super::run::build(&mut self.tree, p, self.pan.at),
                None => pause::build(&mut self.tree, &self.pause_model, &self.pause.return_card),
            },
        };
        if let Some(spec) = self.popup.as_ref().map(|p| p.1.clone()) {
            self.popup = Some((confirm::build(&mut self.tree, &spec), spec));
        }
        for i in 0..self.tree.navs.len() {
            Nav::update(&mut self.tree, i);
        }
        if let (Some(k), None) = (focus, &self.popup) {
            if let Some(n) = page.node(k) {
                nav::focus_grab(&mut self.tree, n);
            }
        }
        let map = self.run_page.as_ref().filter(|_| self.view == View::Run).and_then(|p| p.teleport.clone());
        self.teleport = match (page.area, map, self.teleport.take()) {
            (Some(area), Some(_), Some(v)) => Some(super::teleport::MapView { area, ..v }),
            (Some(area), Some(map), None) => Some(super::teleport::MapView::new(map, area)),
            _ => None,
        };
        self.page = Some(page);
    }

    /// Esc or Start: opens the menu from the drive screen, else steps back like Back does.
    pub fn toggle(&mut self) -> Vec<Effect> {
        if self.is_open() {
            self.press(Action::Back)
        } else {
            self.open();
            vec![]
        }
    }

    /// One direction, accept or back press.
    pub fn press(&mut self, a: Action) -> Vec<Effect> {
        if a == Action::Accept && self.is_typing() {
            self.tree.editing = false;
            return vec![];
        }
        if let Some(fx) = self.teleport_press(a) {
            return fx;
        }
        let Some(root) = self.top().map(|p| p.root) else { return vec![] };
        let Some(n) = Nav::of(&self.tree, root) else { return vec![] };
        let out = Nav::handle(&mut self.tree, n, a);
        let intent = self.top().map_or(Intent::None, |p| p.intent(out));
        if matches!(out, nav::Outcome::Moved(_)) {
            self.pan.follow = true;
            if let Some(page) = &self.page {
                if self.popup.is_none() {
                    self.glide = page.glide_from(&self.tree);
                }
            }
        }
        self.run(intent)
    }

    fn run(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::None => vec![],
            Intent::Press(key) if self.popup.is_some() => self.popup_key(&key),
            Intent::Back => self.back(),
            Intent::Press(key) => self.page_key(&key),
            Intent::Set(key, v) => self.set(&key, v),
        }
    }

    fn back(&mut self) -> Vec<Effect> {
        match self.view {
            View::Pause => self.close_effects(),
            View::Settings => {
                if !self.settings.go_back() {
                    self.pause.leave_settings();
                    self.view = if self.settings_from_run { View::Run } else { View::Pause };
                    self.settings_from_run = false;
                    if self.view == View::Run {
                        self.pause.in_settings = false;
                    }
                }
                self.show(None);
                vec![]
            }
            View::Wreck => self.respawn(),
            View::Run => match self.run_page.as_ref().and_then(|p| p.back_key.clone()) {
                Some(k) => vec![Effect::RunKey(k)],
                None => vec![],
            },
        }
    }

    fn close_effects(&mut self) -> Vec<Effect> {
        self.close();
        vec![]
    }

    fn popup_key(&mut self, key: &str) -> Vec<Effect> {
        self.popup = None;
        self.show(None);
        let cmd = match key {
            "wipe" => {
                self.account.cmds.push(Cmd::Wipe);
                return vec![Effect::WipeProgress];
            }
            "wipe_failed" => {
                self.account.cmds.push(Cmd::Reboot);
                return self.close_effects();
            }
            "later" => Cmd::Later,
            "use_cloud" => Cmd::UseCloud,
            "keep_local" => Cmd::KeepLocal,
            "delete_yes" => Cmd::StartDelete,
            k if k.starts_with("run:") => return vec![Effect::RunKey(k.into())],
            _ => return vec![],
        };
        self.account.cmds.push(cmd);
        vec![]
    }

    /// Puts the cloud's two diverged saves in front of the player, opening the menu if it is closed.
    pub fn show_conflict(&mut self, s: &conflict::Summary) {
        self.open();
        self.open_popup(conflict::spec(s));
    }

    pub fn show_notice(&mut self, body: &str) {
        self.open();
        self.open_popup(notice(body));
    }

    /// Takes the cloud's current state for the account page, rebuilding it only when something shown changed.
    pub fn set_account(&mut self, a: AccountModel) {
        let a = AccountModel { email: std::mem::take(&mut self.model.account.email), code: std::mem::take(&mut self.model.account.code), ..a };
        if a == self.model.account {
            return;
        }
        self.model.account = a;
        if self.is_open() && self.view == View::Settings && self.settings.page == SettingsPage::Account {
            let focus = self.focused_key();
            self.show(focus.as_deref());
        }
    }

    fn focused_key(&self) -> Option<String> {
        let f = self.tree.focus?;
        self.page.as_ref()?.keys.iter().find(|(n, _)| *n == f).map(|(_, k)| k.clone())
    }

    pub fn is_typing(&self) -> bool {
        self.tree.is_text_editing()
    }

    fn edit_text(&mut self, f: impl FnOnce(&mut String)) {
        let (Some(n), Some(key)) = (self.tree.focus, self.focused_key()) else { return };
        let field = match key.as_str() {
            "email" => &mut self.model.account.email,
            "code" => &mut self.model.account.code,
            _ => return,
        };
        f(field);
        let text = field.clone();
        self.tree.set_text(n, &text);
    }

    /// Types `text` if a field is being edited; false means nothing was listening and the caller should treat it as an ordinary input.
    pub fn type_if_editing(&mut self, text: &str) -> bool {
        let editing = self.is_typing();
        if editing {
            self.type_text(text);
        }
        editing
    }

    pub fn type_text(&mut self, text: &str) {
        self.edit_text(|s| s.push_str(text));
    }

    pub fn backspace(&mut self) {
        self.edit_text(|s| {
            s.pop();
        });
    }

    fn account_key(&mut self, key: &str) -> Vec<Effect> {
        let a = &self.model.account;
        let cmd = match key {
            "send_link" => Cmd::SendLink(a.email.trim().to_string()),
            "sign_in" => Cmd::SignIn(a.code.trim().to_string(), a.email.trim().to_string()),
            "sync" => Cmd::SyncNow,
            "sign_out" => Cmd::SignOut,
            "confirm_delete" => Cmd::ConfirmDelete(a.code.trim().to_string()),
            "cancel_delete" => Cmd::CancelDelete,
            "conflict" => Cmd::ShowConflict,
            "delete" => {
                self.open_popup(account::delete_confirm());
                return vec![];
            }
            _ => return vec![],
        };
        self.account.cmds.push(cmd);
        vec![]
    }

    /// The page is rebuilt under the popup and again when it closes; both keep the cursor on the card it was on.
    fn open_popup(&mut self, spec: ConfirmSpec) {
        self.popup = Some((Page::new(0), spec));
        self.show(None);
    }

    fn page_key(&mut self, key: &str) -> Vec<Effect> {
        match self.view {
            View::Pause => self.pause_key(key),
            View::Settings => self.settings_key(key),
            View::Wreck => self.respawn(),
            View::Run => self.run_key(key),
        }
    }

    fn run_key(&mut self, key: &str) -> Vec<Effect> {
        if key == "settings" {
            self.settings_from_run = true;
            self.settings.page = SettingsPage::List;
            self.view = View::Settings;
            self.show(None);
            return vec![];
        }
        let key = if key == "back" { self.run_page.as_ref().and_then(|p| p.back_key.clone()).unwrap_or_else(|| "back".into()) } else { key.to_string() };
        vec![Effect::RunKey(key)]
    }

    /// Shows a rally-run screen over the game; the cursor stays on the card it was on when the same screen is refreshed.
    pub fn open_run(&mut self, page: super::run::RunPage) {
        let same = self.view == View::Run && self.is_open() && self.run_page.as_ref().is_some_and(|p| p.id == page.id);
        let keep = if same { self.page.as_ref().and_then(|p| p.selected_card(&self.tree)) } else { None };
        // A map page keeps its cursor by key and its pan; a new one starts on its opening tile.
        let keep_key = if same && page.skills.is_some() { self.focused_key() } else { None };
        if !same {
            self.pan = Pan { follow: true, snap: true, ..Pan::default() };
            self.teleport = None;
        }
        self.pause.armed = true;
        self.pause.open = true;
        self.pause.in_settings = false;
        self.popup = None;
        self.settings_from_run = false;
        if let Some(spec) = page.confirm.clone() {
            self.popup = Some((Page::new(0), spec));
        }
        self.run_page = Some(page);
        if let (Some(i), Some(p)) = (keep, self.run_page.as_mut()) {
            p.selected = i.min(p.entries.len().saturating_sub(1));
        }
        self.view = View::Run;
        self.show(keep_key.as_deref());
    }

    /// The stage-cleared picture to paint, when that screen is up.
    pub fn results(&self) -> Option<&super::results::Results> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.results.as_ref())
    }

    pub fn gift(&self) -> Option<&super::gift::Gift> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.gift.as_ref())
    }

    pub fn roadmap(&self) -> Option<&super::roadmap::Roadmap> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.roadmap.as_ref())
    }

    /// Whether the stage replay is up: the game keeps running behind it.
    pub fn replay_up(&self) -> bool {
        self.run_up() && self.run_page.as_ref().is_some_and(|p| p.replay)
    }

    /// Whether a rally-run screen is up.
    pub fn run_up(&self) -> bool {
        self.is_open() && self.view == View::Run && self.popup.is_none()
    }

    fn pause_key(&mut self, key: &str) -> Vec<Effect> {
        match key {
            "Resume" => self.close_effects(),
            "Reset to road" => {
                self.close();
                vec![Effect::ResetToRoad]
            }
            "Quit run" => {
                self.close();
                vec![Effect::QuitRun]
            }
            k if self.pause_model.extras.iter().any(|e| e == k) => {
                self.close();
                vec![Effect::RunKey(k.into())]
            }
            "Settings" => {
                self.pause.pick(key);
                self.settings.page = SettingsPage::List;
                self.view = View::Settings;
                self.show(None);
                vec![]
            }
            "Photo Mode" => {
                self.pause.return_card = key.into();
                self.close();
                vec![Effect::PhotoMode]
            }
            _ => vec![],
        }
    }

    /// Starts waiting for the key or pad press to bind to a `slot:action` button; false if `key` isn't one.
    fn start_capture(&mut self, key: &str) -> bool {
        let Some((slot, action)) = key.split_once(':') else { return false };
        let Some(i) = settings::BINDINGS.iter().position(|b| b.0 == action) else { return false };
        let Some(s) = [SLOT_KEYBOARD, SLOT_CONTROLLER].iter().position(|x| *x == slot) else { return false };
        self.capture = Some((i, s));
        self.model.capturing = Some(key.into());
        self.show(Some(key));
        true
    }

    pub fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn cancel_capture(&mut self) {
        if let Some((i, s)) = self.capture.take() {
            self.model.capturing = None;
            self.show(Some(&format!("{}:{}", [SLOT_KEYBOARD, SLOT_CONTROLLER][s], settings::BINDINGS[i].0)));
        }
    }

    /// The press the player made while a binding button waited; a press from the other kind of device keeps waiting.
    pub fn capture(&mut self, ev: Ev) -> Vec<Effect> {
        let Some((i, s)) = self.capture else { return vec![] };
        let slot = [SLOT_KEYBOARD, SLOT_CONTROLLER][s];
        if !self.remap.rebind(REBINDABLE[i].0, slot, ev) {
            return vec![];
        }
        self.capture = None;
        self.model.capturing = None;
        self.refresh_binds();
        self.show(Some(&format!("{slot}:{}", settings::BINDINGS[i].0)));
        vec![Effect::Bindings(bindings_to_json(&self.remap.bindings))]
    }

    /// Takes the saved `input_bindings` setting.
    pub fn set_bindings(&mut self, saved: &Value) {
        self.remap.bindings = bindings_from_json(saved);
        self.refresh_binds();
    }

    fn refresh_binds(&mut self) {
        self.model.binds = REBINDABLE.iter().map(|(a, _)| [SLOT_KEYBOARD, SLOT_CONTROLLER].map(|s| describe(self.remap.current_event(*a, s)))).collect();
    }

    pub fn open_wreck(&mut self) {
        self.open();
        self.view = View::Wreck;
        self.show(None);
    }

    pub fn wreck_up(&self) -> bool {
        self.is_open() && self.view == View::Wreck && self.popup.is_none()
    }

    /// Every page but the Wrecked one pauses the game; a wreck keeps rolling behind its page.
    pub fn pause_up(&self) -> bool {
        self.is_open() && self.view == View::Pause && self.popup.is_none()
    }

    pub fn pauses(&self) -> bool {
        self.is_open() && !self.wreck_up() && !self.replay_up()
    }

    fn respawn(&mut self) -> Vec<Effect> {
        self.close();
        vec![Effect::Respawn]
    }

    /// Takes the weather ids the Dev page's weather button steps through, and the one forced now ("" for Auto).
    pub fn set_weathers(&mut self, ids: Vec<String>, forced: &str) {
        self.weathers = ids;
        self.model.dev_weather = if forced.is_empty() { "Auto".into() } else { forced.to_string() };
    }

    /// Once per frame with the clock in seconds: the cloud cover goes up with the account request and stays at least `MIN_COVER_VISIBLE_SEC`.
    pub fn tick_busy(&mut self, now: f64) {
        match (&mut self.busy, self.model.account.busy) {
            (None, true) => self.busy = Some(Busy::cover(now)),
            (Some(b), false) if b.showing() => self.busy_until = now + b.end(now),
            _ => {}
        }
        if self.busy.as_ref().is_some_and(|b| !b.showing()) && now >= self.busy_until {
            self.busy = None;
        }
    }

    /// Shows the failure notice; false (nothing shown) when another popup is already up, as `ConfirmPopup.open` refuses to stack.
    pub fn show_wipe_failed(&mut self) -> bool {
        if self.popup.is_some() {
            return false;
        }
        self.open();
        self.open_popup(super::account::wipe_failed());
        true
    }

    /// Headline and detail for the cover: the wipe has its own words, other cloud calls a generic one.
    pub fn busy_text(&self) -> (&'static str, &'static str) {
        if self.model.account.wiping { ("Wiping your progress…", "Clearing your cloud save…") } else { ("Syncing your progress…", "") }
    }

    pub fn busy_visible(&self) -> bool {
        self.busy.is_some()
    }

    fn notice(&mut self, body: &str) -> Vec<Effect> {
        self.open_popup(notice(body));
        vec![]
    }

    fn settings_key(&mut self, key: &str) -> Vec<Effect> {
        if key == "back" {
            return self.back();
        }
        if let Some(v) = key.strip_prefix("option:").and_then(|v| v.parse::<i64>().ok()) {
            let fx = match self.settings.page {
                SettingsPage::Display => {
                    self.model.fps = v;
                    Effect::Fps(v)
                }
                SettingsPage::Camera => {
                    self.model.camera = v;
                    Effect::Camera(v)
                }
                _ => {
                    self.model.scheme = v;
                    Effect::Scheme(v)
                }
            };
            self.show(Some(key));
            return vec![fx];
        }
        match key {
            "wipe" => {
                self.open_popup(confirm::wipe_progress(&wipe_body(self.model.account.signed_in)));
                vec![]
            }
            "fullscreen" => {
                self.model.fullscreen = !self.model.fullscreen;
                self.show(Some(key));
                vec![Effect::Fullscreen(self.model.fullscreen)]
            }
            "racing_line" => {
                self.model.racing_line = !self.model.racing_line;
                self.show(Some(key));
                vec![Effect::RacingLine(self.model.racing_line)]
            }
            "steer_assist" => {
                self.model.steer_assist = !self.model.steer_assist;
                self.show(Some(key));
                vec![Effect::SteerAssist(self.model.steer_assist)]
            }
            "dev_money" => {
                self.model.dev_status = format!("Added {}.", ui::number::money(settings::DEV_MONEY_GRANT));
                self.show(Some(key));
                vec![Effect::DevMoney]
            }
            "dev_weather" => {
                let ids: Vec<&str> = std::iter::once("").chain(self.weathers.iter().map(String::as_str)).collect();
                let now = if self.model.dev_weather == "Auto" { "" } else { self.model.dev_weather.as_str() };
                let at = ids.iter().position(|w| *w == now).unwrap_or(0);
                let next = ids[(at + 1) % ids.len()].to_string();
                self.model.dev_weather = if next.is_empty() { "Auto".into() } else { next.clone() };
                self.show(Some(key));
                vec![Effect::DevWeather(next)]
            }
            "dev_mode" => {
                self.model.dev_mode = !self.model.dev_mode;
                self.show(Some(key));
                vec![Effect::DevMode(self.model.dev_mode)]
            }
            k if settings::CATEGORIES.iter().any(|(c, _)| *c == k) || k == "dev" => {
                self.settings.open(k);
                self.show(None);
                vec![]
            }
            "email" | "code" | "send_link" | "sign_in" | "sync" | "sign_out" | "delete" | "confirm_delete" | "cancel_delete" | "conflict" if self.settings.page == SettingsPage::Account => self.account_key(key),
            "reset_bindings" if self.settings.page == SettingsPage::Controls => {
                self.remap.reset_defaults();
                self.refresh_binds();
                self.show(Some(key));
                vec![Effect::Bindings(bindings_to_json(&self.remap.bindings))]
            }
            k if self.settings.page == SettingsPage::Controls && self.start_capture(k) => vec![],
            _ => self.notice("The dev actions are not built yet."),
        }
    }

    fn set(&mut self, key: &str, v: f32) -> Vec<Effect> {
        let fx = match (self.view, key) {
            (View::Settings, "master") => {
                self.model.master = v;
                Effect::Master(v)
            }
            (View::Settings, "music") => {
                self.model.music = v;
                Effect::Music(v)
            }
            _ => return vec![],
        };
        self.show(Some(key));
        vec![fx]
    }

    /// The widget under `p` (logical pixels) that can take the cursor, topmost first.
    fn hit(&self, p: [f32; 2]) -> Option<NodeId> {
        let root = self.top()?.root;
        let t = &self.tree;
        let clipped = |i: NodeId| t.ancestors(i).any(|a| matches!(t.n(a).kind, Kind::Scroll { .. }) && !t.n(a).rect.contains(p));
        t.descendants(root).into_iter().rev().find(|&i| nav::is_focusable(t, i) && t.on_screen(i) && t.n(i).rect.contains(p) && !clipped(i))
    }

    /// A press: starts a card drag on a card page (unless it lands on a button outside the cards, like Back), else puts the cursor on the widget under `p` (a slider also jumps to `p`).
    pub fn pointer_down(&mut self, p: [f32; 2]) -> Vec<Effect> {
        self.cancel_capture();
        self.drag = None;
        self.scroll = None;
        self.glide = None;
        self.pressed = None;
        self.pan.drag = None;
        if let Some(v) = self.teleport.as_mut().filter(|_| self.popup.is_none()) {
            let r = self.tree.n(v.area).rect;
            if r.contains(p) {
                v.drag = Some((p, v.centre, false));
                return vec![];
            }
        }
        if let (None, Some(map)) = (&self.popup, self.page.as_ref().and_then(|pg| pg.map.as_ref())) {
            if self.tree.n(map.view).rect.contains(p) {
                self.pan.drag = Some(PanDrag { start: p, from: map.pan(&self.tree), moved: false });
                self.pressed = self.hit(p).filter(|&n| map.tile(n).is_some());
                return vec![];
            }
        }
        if self.popup.is_none() {
            let off_cards = self.hit(p).is_some() && self.page.as_ref().is_some_and(|pg| pg.card_at(&self.tree, p).is_none());
            if let Some(page) = self.page.as_ref().filter(|pg| pg.carousel.is_some() && !off_cards) {
                self.drag = Some(Drag { start: p, row_x: page.row_x(&self.tree), moved: false });
                return vec![];
            }
        }
        let hit = self.hit(p);
        if !hit.is_some_and(|n| matches!(self.tree.n(n).kind, Kind::Slider { .. })) {
            self.scroll = self.scroll_at(p);
        }
        let Some(n) = hit else { return vec![] };
        self.tree.focus = Some(n);
        self.tree.editing = false;
        self.pressed = Some(n);
        self.slide_to(n, p)
    }

    fn scroll_at(&self, p: [f32; 2]) -> Option<ScrollDrag> {
        let root = self.top()?.root;
        let node = self.tree.descendants(root).into_iter().find(|&i| matches!(self.tree.n(i).kind, Kind::Scroll { .. }) && self.tree.n(i).rect.contains(p))?;
        let Kind::Scroll { scroll_y, .. } = self.tree.n(node).kind else { return None };
        Some(ScrollDrag { node, start: p[1], from: scroll_y, moved: false })
    }

    fn set_scroll(&mut self, node: NodeId, y: f32) {
        if let Kind::Scroll { scroll_y, .. } = &mut self.tree.m(node).kind {
            *scroll_y = y.max(0.0);
        }
        self.tree.dirty_layout = true;
    }

    /// A mouse wheel notch (positive `dy` scrolls down) over the page's scroll list.
    pub fn wheel(&mut self, dy: f32) {
        if let Some(v) = self.teleport.as_mut().filter(|_| self.popup.is_none()) {
            let r = self.tree.n(v.area).rect;
            v.wheel(r, -dy.signum());
            return;
        }
        if let Some(map) = self.page.as_ref().and_then(|pg| pg.map.as_ref()).filter(|_| self.popup.is_none()) {
            let at = map.pan(&self.tree);
            let to = map.clamp(self.tree.n(map.view).rect, [at[0], at[1] - dy.signum() * WHEEL_STEP]);
            map.set_pan(&mut self.tree, to);
            self.pan = Pan { at: Some(to), follow: false, ..std::mem::take(&mut self.pan) };
            return;
        }
        let Some(root) = self.top().map(|p| p.root) else { return };
        let Some(node) = self.tree.descendants(root).into_iter().find(|&i| matches!(self.tree.n(i).kind, Kind::Scroll { .. })) else { return };
        let Kind::Scroll { scroll_y, .. } = self.tree.n(node).kind else { return };
        self.set_scroll(node, scroll_y + dy.signum() * WHEEL_STEP);
    }

    fn slide_to(&mut self, n: NodeId, p: [f32; 2]) -> Vec<Effect> {
        let rect = self.tree.n(n).rect;
        let Kind::Slider { min, max, step, editable: true, .. } = self.tree.n(n).kind else { return vec![] };
        let t = ((p[0] - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        let mut v = min + (max - min) * t;
        if step > 0.0 {
            v = (min + ((v - min) / step).round() * step).clamp(min, max);
        }
        let Some(key) = self.top().and_then(|pg| pg.keys.iter().find(|(i, _)| *i == n).map(|(_, k)| k.clone())) else { return vec![] };
        self.set(&key, v)
    }

    pub fn pointer_move(&mut self, p: [f32; 2]) -> Vec<Effect> {
        if let Some(v) = self.teleport.as_mut() {
            if let Some((start, from, moved)) = v.drag {
                let delta = [p[0] - start[0], p[1] - start[1]];
                if moved || delta[0].hypot(delta[1]) > SCROLL_DRAG_THRESHOLD {
                    let r = self.tree.n(v.area).rect;
                    v.drag = Some((start, from, true));
                    v.drag_to(r, from, delta);
                }
                return vec![];
            }
        }
        if let (Some(d), Some(map)) = (&mut self.pan.drag, self.page.as_ref().and_then(|pg| pg.map.as_ref())) {
            let delta = [p[0] - d.start[0], p[1] - d.start[1]];
            if d.moved || delta[0].hypot(delta[1]) > SCROLL_DRAG_THRESHOLD {
                d.moved = true;
                self.pressed = None;
                self.pan.follow = false;
                let to = map.clamp(self.tree.n(map.view).rect, [d.from[0] + delta[0], d.from[1] + delta[1]]);
                map.set_pan(&mut self.tree, to);
                self.pan.at = Some(to);
            }
            return vec![];
        }
        if let (Some(d), Some(page)) = (&mut self.drag, &self.page) {
            let dx = p[0] - d.start[0];
            if d.moved || dx.abs() > 4.0 {
                d.moved = true;
                page.set_row_x(&mut self.tree, d.row_x + dx);
            }
            return vec![];
        }
        if let Some(d) = &mut self.scroll {
            let dy = p[1] - d.start;
            if d.moved || dy.abs() > SCROLL_DRAG_THRESHOLD {
                d.moved = true;
                self.pressed = None;
                let (node, y) = (d.node, d.from - dy);
                self.set_scroll(node, y);
            }
        }
        match self.pressed {
            Some(n) if matches!(self.tree.n(n).kind, Kind::Slider { .. }) && self.tree.focus == Some(n) => self.slide_to(n, p),
            _ => vec![],
        }
    }

    /// A release: ends a card drag (snapping to a card), presses the card or button that was tapped.
    pub fn pointer_up(&mut self, p: [f32; 2]) -> Vec<Effect> {
        if let Some(v) = self.teleport.as_mut() {
            if let Some((_, _, moved)) = v.drag.take() {
                if moved {
                    return vec![];
                }
                // A tap on the cursor teleports; anywhere else on the map moves the cursor there.
                let r = self.tree.n(v.area).rect;
                let c = v.to_screen(r, v.cursor);
                if (p[0] - c[0]).hypot(p[1] - c[1]) <= super::teleport::TAP_PX {
                    return self.teleport_go();
                }
                v.cursor = v.to_world(r, p);
                return vec![];
            }
        }
        if let Some(d) = self.pan.drag.take() {
            let Some(n) = self.pressed.take().filter(|&n| !d.moved && self.hit(p) == Some(n)) else { return vec![] };
            // A tap on the tile under the cursor buys it; on another tile it moves the cursor there.
            if self.tree.focus == Some(n) {
                return self.press(Action::Accept);
            }
            self.tree.focus = Some(n);
            self.pan.follow = true;
            return vec![];
        }
        if let Some(d) = self.drag.take() {
            let Some(page) = &self.page else { return vec![] };
            let selected = page.selected_card(&self.tree);
            if d.moved {
                let x = page.row_x(&self.tree);
                page.end_drag(&mut self.tree, selected.unwrap_or(0), x);
                self.glide = page.glide_from(&self.tree);
                return vec![];
            }
            let Some(i) = page.card_at(&self.tree, p) else { return vec![] };
            if Some(i) == selected {
                return self.press(Action::Accept);
            }
            page.select_card(&mut self.tree, i);
            self.glide = page.glide_from(&self.tree);
            return vec![];
        }
        self.scroll = None;
        let Some(n) = self.pressed.take() else { return vec![] };
        if self.hit(p) == Some(n) && matches!(self.tree.n(n).kind, Kind::Button { .. } | Kind::TextField { .. }) {
            return self.press(Action::Accept);
        }
        vec![]
    }

    /// Steps the card row's slide, and the skill tree map's pan towards the cursor.
    pub fn glide_tick(&mut self, dt: f32) {
        if let Some(v) = self.teleport.as_mut() {
            let r = self.tree.n(v.area).rect;
            v.tick(r, dt);
            return;
        }
        if let Some(map) = self.page.as_ref().and_then(|pg| pg.map.as_ref()) {
            map.show_info(&mut self.tree);
            let target = self.tree.focus.filter(|&f| map.tile(f).is_some()).and_then(|f| map.pan_to(&self.tree, f));
            if let (Some(to), true, None) = (target, self.pan.follow, &self.pan.drag) {
                let at = if std::mem::take(&mut self.pan.snap) { to } else {
                    let now = map.pan(&self.tree);
                    let k = 1.0 - (-PAN_FOLLOW * dt).exp();
                    [now[0] + (to[0] - now[0]) * k, now[1] + (to[1] - now[1]) * k]
                };
                map.set_pan(&mut self.tree, at);
                self.pan.at = Some(at);
            }
            return;
        }
        if let (None, None, Some(page)) = (&self.glide, &self.drag, &self.page) {
            // Card widths are only known once laid out, so a row at rest re-centres on its card every frame.
            page.sync_carousel(&mut self.tree);
        }
        let (Some(g), Some(page)) = (&mut self.glide, &self.page) else { return };
        let (x, done) = g.step(dt);
        page.set_row_x(&mut self.tree, x);
        if done {
            self.glide = None;
        }
    }

    /// Once per frame: the opening cursor grabs of every page in the tree.
    pub fn update(&mut self) {
        for i in 0..self.tree.navs.len() {
            Nav::update(&mut self.tree, i);
        }
    }

    /// The teleport map's arrows and Accept: arrows move the cursor, Accept teleports (or goes back, on Back). `None` when that page isn't up.
    fn teleport_press(&mut self, a: Action) -> Option<Vec<Effect>> {
        let v = self.teleport.as_mut().filter(|_| self.popup.is_none())?;
        let r = self.tree.n(v.area).rect;
        let dir = match a {
            Action::Up => [0.0, -1.0],
            Action::Down => [0.0, 1.0],
            Action::Left => [-1.0, 0.0],
            Action::Right => [1.0, 0.0],
            Action::Accept => {
                let on_back = self.focused_key().as_deref() == Some(super::teleport::BACK);
                return Some(if on_back { self.back() } else { self.teleport_go() });
            }
            _ => return None,
        };
        v.step(r, dir);
        Some(vec![])
    }

    fn teleport_go(&mut self) -> Vec<Effect> {
        let Some(v) = &self.teleport else { return vec![] };
        let key = crate::world_systems::run::game::roam::teleport_key(v.cursor);
        self.run_key(&key)
    }

    /// A stick moved while the teleport map is up: `axis` 0 and 1 are the left stick's x and y, 2 the right stick's y. False when the map isn't up.
    pub fn map_stick(&mut self, axis: usize, value: f32) -> bool {
        let Some(v) = self.teleport.as_mut() else { return false };
        v.stick[axis.min(2)] = value;
        true
    }

    pub fn roots(&self) -> Vec<NodeId> {
        self.page.iter().map(|p| p.root).chain(self.popup.iter().map(|p| p.0.root)).collect()
    }
}
