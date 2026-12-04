//! The menu controller: which page is up (pause, settings, garage, tune, a popup over any), and what each press on it does.

use super::common::{Glide, Intent, Page};
use super::deliveries::{self, Row};
use super::confirm::{self, Action as PopupAction, ConfirmSpec};
use super::garage::{self, CarRow};
use super::pause::{self, Pause, PauseEffect, PauseModel};
use super::rest_stop::{self, BackTo, RestStopModel};
use super::store::{self, StoreModel, StoreRow};
use crate::cloud::busy::Busy;
use crate::input::actions::Ev;
use crate::input::bindings::describe;
use crate::input::remap::{bindings_from_json, bindings_to_json, Remap, REBINDABLE, SLOT_CONTROLLER, SLOT_KEYBOARD};
use serde_json::Value;
use super::account::{self, Cmd, Driver};
use super::conflict;
use super::settings::{self, AccountModel, Settings, SettingsModel, SettingsPage};
use super::tuning;
use super::wreck;
use ui::layout::{Kind, NodeId};
use ui::nav::{self, Action, Nav};
use ui::Tree;

/// What the host must apply after a press; the menus own their own state, the game owns the rest.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    ResetToRoad,
    Respawn,
    OpenMap,
    Master(f32),
    Music(f32),
    Fps(i64),
    Fullscreen(bool),
    Camera(i64),
    Scheme(i64),
    Tune([f32; 3]),
    TogglePart(usize),
    StockTires,
    FitEngine(String),
    Drive(String),
    WipeProgress,
    Buy(StoreRow),
    Bindings(Value),
    StartDelivery { teleport: usize, delivery: usize },
    StartDeliveryHere { teleport: usize, delivery: usize },
    PhotoMode,
    Rally(String),
    DevMoney,
    DevUnlock,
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
    Garage,
    Tune,
    Parts(rest_stop::View),
    Store,
    Deliveries,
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

pub struct Menus {
    pub tree: Tree,
    pub page: Option<Page>,
    pub pause: Pause,
    pub settings: Settings,
    pub model: SettingsModel,
    pub tune: [f32; 3],
    pub cars: Vec<CarRow>,
    pub glide: Option<Glide>,
    pub account: Driver,
    pub store: Option<StoreModel>,
    pub remap: Remap,
    run_page: Option<super::run::RunPage>,
    settings_from_run: bool,
    deliveries: Vec<Row>,
    rallies: Vec<String>,
    weathers: Vec<String>,
    at_point: bool,
    respawn_at: String,
    capture: Option<(usize, usize)>,
    busy: Option<Busy>,
    busy_until: f64,
    garage: RestStopModel,
    /// The engine page was opened from a shop's stock, so Back returns there.
    engines_from_store: bool,
    keep_at: usize,
    pending: Option<usize>,
    popup: Option<(Page, ConfirmSpec)>,
    view: View,
    drag: Option<Drag>,
    scroll: Option<ScrollDrag>,
    pressed: Option<NodeId>,
}

impl Default for Menus {
    fn default() -> Self {
        let mut pause = Pause::default();
        pause.set_armed(true);
        let mut m = Menus { run_page: None, settings_from_run: false, remap: Remap::default(), deliveries: vec![], rallies: vec![], weathers: vec![], at_point: false, respawn_at: String::new(), capture: None, busy: None, busy_until: 0.0, tree: Tree::new(), page: None, pause, settings: Settings::new(), model: SettingsModel::default(), tune: [0.0; 3], cars: vec![], glide: None, account: Driver::default(), store: None, garage: RestStopModel::default(), engines_from_store: false, keep_at: 0, pending: None, popup: None, view: View::Pause, drag: None, scroll: None, pressed: None };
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
        self.at_point = false;
        self.engines_from_store = false;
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
            View::Pause => pause::build(&mut self.tree, &PauseModel::run(), &self.pause.return_card),
            View::Settings => settings::build(&mut self.tree, self.settings.page, &self.model),
            View::Garage => garage::build(&mut self.tree, &self.cars),
            View::Tune => tuning::build(&mut self.tree, self.tune),
            View::Parts(v) => {
                rest_stop::build(&mut self.tree, v, &self.garage, self.keep_at)
            }
            View::Deliveries => {
                let jobs: Vec<_> = self.deliveries.iter().map(|r| r.job.clone()).collect();
                let title = if self.at_point { "Delivery Jobs" } else { "All Delivery Jobs" };
                deliveries::build(&mut self.tree, title, &jobs, !self.at_point)
            }
            View::Wreck => wreck::build(&mut self.tree, &self.respawn_at),
            View::Run => match &self.run_page {
                Some(p) => super::run::build(&mut self.tree, p),
                None => pause::build(&mut self.tree, &PauseModel::run(), &self.pause.return_card),
            },
            View::Store => match &self.store {
                Some(m) => store::build(&mut self.tree, m, self.keep_at),
                None => pause::build(&mut self.tree, &PauseModel::run(), &self.pause.return_card),
            },
        };
        if self.popup.is_none() {
            self.keep_at = 0;
        }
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
        let Some(root) = self.top().map(|p| p.root) else { return vec![] };
        let Some(n) = Nav::of(&self.tree, root) else { return vec![] };
        let out = Nav::handle(&mut self.tree, n, a);
        let intent = self.top().map_or(Intent::None, |p| p.intent(out));
        if matches!(out, nav::Outcome::Moved(_)) {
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
            View::Store => self.close_effects(),
            View::Wreck => self.respawn(),
            View::Run => match self.run_page.as_ref().and_then(|p| p.back_key.clone()) {
                Some(k) => vec![Effect::RunKey(k)],
                None => vec![],
            },
            View::Deliveries if self.at_point => self.close_effects(),
            View::Deliveries => {
                self.pause.return_card = "Deliveries".into();
                self.view = View::Pause;
                self.show(None);
                vec![]
            }
            View::Parts(rest_stop::View::Engines) if self.engines_from_store => {
                self.engines_from_store = false;
                self.view = View::Store;
                self.show(None);
                vec![]
            }
            View::Parts(v) => {
                match rest_stop::back_target(v, rest_stop::View::Shop) {
                    BackTo::Show(to) => self.view = View::Parts(to),
                    BackTo::Close => {
                        self.pause.return_card = "Parts".into();
                        self.view = View::Pause;
                    }
                }
                self.show(None);
                vec![]
            }
            View::Garage | View::Tune => {
                self.pause.return_card = if self.view == View::Garage { "Garage" } else { "Tune car" }.into();
                self.view = View::Pause;
                self.show(None);
                vec![]
            }
        }
    }

    fn close_effects(&mut self) -> Vec<Effect> {
        self.close();
        vec![]
    }

    fn popup_key(&mut self, key: &str) -> Vec<Effect> {
        self.popup = None;
        self.show(None);
        if key == "buy_yes" {
            let row = self.pending.take().and_then(|i| self.store.as_ref()?.rows.get(i).cloned());
            return row.map(Effect::Buy).into_iter().collect();
        }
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
        self.keep_at = self.page.as_ref().and_then(|p| p.selected_card(&self.tree)).unwrap_or(0);
        self.popup = Some((Page::new(0), spec));
        self.show(None);
    }

    fn page_key(&mut self, key: &str) -> Vec<Effect> {
        match self.view {
            View::Pause => self.pause_key(key),
            View::Settings => self.settings_key(key),
            View::Garage => match key {
                "back" => self.back(),
                k => match k.strip_prefix("car:") {
                    Some(id) if self.cars.iter().any(|c| c.id == id && c.locked) => {
                        self.show_cant_change_cars("You can't change cars until it's finished.");
                        vec![]
                    }
                    Some(id) if self.cars.iter().any(|c| c.id == id && !c.current) => {
                        self.close();
                        vec![Effect::Drive(id.into())]
                    }
                    _ => vec![],
                },
            },
            View::Deliveries => self.deliveries_key(key),
            View::Wreck => self.respawn(),
            View::Run => self.run_key(key),
            View::Parts(v) => self.parts_key(v, key),
            View::Store => self.store_key(key),
            View::Tune => match key {
                "back" => self.back(),
                "reset" => {
                    self.tune = [0.0; 3];
                    self.show(Some("reset"));
                    vec![Effect::Tune(self.tune)]
                }
                _ => vec![],
            },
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
        let same = self.view == View::Run && self.is_open() && self.run_page.as_ref().is_some_and(|p| p.title == page.title);
        let keep = if same { self.page.as_ref().and_then(|p| p.selected_card(&self.tree)) } else { None };
        self.pause.armed = true;
        self.pause.open = true;
        self.pause.in_settings = false;
        self.popup = None;
        self.settings_from_run = false;
        self.run_page = Some(page);
        if let (Some(i), Some(p)) = (keep, self.run_page.as_mut()) {
            p.selected = i.min(p.entries.len().saturating_sub(1));
        }
        self.view = View::Run;
        self.show(None);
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
            "Map" => {
                self.close();
                vec![Effect::OpenMap]
            }
            "Settings" => {
                self.pause.pick(key);
                self.settings.page = SettingsPage::List;
                self.view = View::Settings;
                self.show(None);
                vec![]
            }
            "Deliveries" => {
                self.at_point = false;
                self.view = View::Deliveries;
                self.show(None);
                vec![]
            }
            "Photo Mode" => {
                self.pause.return_card = key.into();
                self.close();
                vec![Effect::PhotoMode]
            }
            "Garage" => {
                self.view = View::Garage;
                self.show(None);
                vec![]
            }
            "Tune car" => {
                self.view = View::Tune;
                self.show(None);
                vec![]
            }
            "Parts" => {
                self.engines_from_store = false;
                self.view = View::Parts(rest_stop::View::Shop);
                self.show(None);
                vec![]
            }
            _ => vec![],
        }
    }

    /// Takes the driven car's parts page from the game: header, parts and engine rows.
    pub fn set_parts(&mut self, m: RestStopModel) {
        self.garage = m;
        if self.is_open() && matches!(self.view, View::Parts(_)) {
            self.rebuild_in_place();
        }
    }

    pub fn set_cars(&mut self, cars: Vec<CarRow>) {
        self.cars = cars;
        if self.is_open() && self.view == View::Garage {
            self.rebuild_in_place();
        }
    }

    pub fn set_tune(&mut self, t: [f32; 3]) {
        self.tune = t;
    }

    fn rebuild_in_place(&mut self) {
        self.keep_at = self.page.as_ref().and_then(|p| p.selected_card(&self.tree)).unwrap_or(0);
        self.show(None);
    }

    fn parts_key(&mut self, v: rest_stop::View, key: &str) -> Vec<Effect> {
        use rest_stop::View as V;
        let to = match key {
            "back" => return self.back(),
            "view:upgrades" => Some(V::Upgrades),
            "view:tires" => Some(V::Tires),
            "view:drivetrains" => Some(V::Drivetrains),
            "view:engines" => Some(V::Engines),
            _ => None,
        };
        if let Some(to) = to {
            self.view = View::Parts(to);
            self.show(None);
            return vec![];
        }
        let fx = if key == "stock_tires" {
            vec![Effect::StockTires]
        } else if let Some(i) = key.strip_prefix("toggle:").and_then(|i| i.parse::<usize>().ok()).filter(|&i| i < self.garage.parts.len()) {
            vec![Effect::TogglePart(i)]
        } else if let Some(id) = key.strip_prefix("fit:") {
            vec![Effect::FitEngine(id.into())]
        } else {
            vec![]
        };
        self.view = View::Parts(v);
        self.rebuild_in_place();
        fx
    }

    /// Opens (or refreshes, after a buy) a shop's stock page over the game, whether or not the pause menu is up.
    pub fn open_store(&mut self, m: StoreModel) {
        if self.view == View::Store && self.is_open() {
            self.store = Some(m);
            self.rebuild_in_place();
            return;
        }
        self.open();
        self.store = Some(m);
        self.view = View::Store;
        self.show(None);
    }

    /// A delivery point's job list is the page showing (no confirm popup over it).
    pub fn service_up(&self) -> bool {
        self.is_open() && self.view == View::Deliveries && self.at_point && self.popup.is_none()
    }

    /// The shop's stock page is the one showing (no confirm popup over it).
    pub fn store_up(&self) -> bool {
        self.is_open() && self.view == View::Store && self.popup.is_none()
    }

    fn store_key(&mut self, key: &str) -> Vec<Effect> {
        if key == "back" {
            return self.back();
        }
        if key == "engine" {
            self.engines_from_store = true;
            self.view = View::Parts(rest_stop::View::Engines);
            self.show(None);
            return vec![];
        }
        let Some(i) = key.strip_prefix("buy:").and_then(|i| i.parse::<usize>().ok()) else { return vec![] };
        let Some(m) = &self.store else { return vec![] };
        let Some(row) = m.rows.get(i) else { return vec![] };
        let spec = store::confirm_spec(row, m.money);
        self.pending = Some(i);
        self.open_popup(spec);
        vec![]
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

    /// Opens the jobs on offer at the delivery point the car has stopped at; picking one starts it there.
    pub fn open_service(&mut self, rows: Vec<Row>) {
        self.open();
        self.deliveries = rows;
        self.at_point = true;
        self.view = View::Deliveries;
        self.show(None);
    }

    /// The Wrecked page, with the point the car goes back to ("" for the spawn).
    pub fn open_wreck(&mut self, at: &str) {
        self.open();
        self.respawn_at = at.into();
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
        self.is_open() && !self.wreck_up()
    }

    fn respawn(&mut self) -> Vec<Effect> {
        self.close();
        vec![Effect::Respawn]
    }

    /// Takes the level's rally names for the Dev page's rally button, and the one now showing ("" for none).
    pub fn set_rallies(&mut self, names: Vec<String>, active: &str) {
        self.rallies = names;
        self.model.dev_rally = if active.is_empty() { "None".into() } else { active.to_string() };
    }

    /// Takes the weather ids the Dev page's weather button steps through, and the one forced now ("" for Auto).
    pub fn set_weathers(&mut self, ids: Vec<String>, forced: &str) {
        self.weathers = ids;
        self.model.dev_weather = if forced.is_empty() { "Auto".into() } else { forced.to_string() };
    }

    /// Takes the jobs the Deliveries page lists.
    pub fn set_deliveries(&mut self, rows: Vec<Row>) {
        self.deliveries = rows;
    }

    fn deliveries_key(&mut self, key: &str) -> Vec<Effect> {
        if key == "back" {
            return self.back();
        }
        let Some(r) = key.strip_prefix("job:").and_then(|i| i.parse::<usize>().ok()).and_then(|i| self.deliveries.get(i)) else { return vec![] };
        let (teleport, delivery) = (r.teleport, r.delivery);
        let fx = if self.at_point { Effect::StartDeliveryHere { teleport, delivery } } else { Effect::StartDelivery { teleport, delivery } };
        self.close();
        vec![fx]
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

    pub fn show_cant_change_cars(&mut self, body: &str) {
        self.open_popup(confirm::cant_change_cars(body));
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
            "dev_rally" => {
                let ids: Vec<&str> = std::iter::once("").chain(self.rallies.iter().map(String::as_str)).collect();
                let now = if self.model.dev_rally == "None" { "" } else { self.model.dev_rally.as_str() };
                let at = ids.iter().position(|r| *r == now).unwrap_or(0);
                let next = ids[(at + 1) % ids.len()].to_string();
                self.model.dev_rally = if next.is_empty() { "None".into() } else { next.clone() };
                self.show(Some(key));
                vec![Effect::Rally(next)]
            }
            "fullscreen" => {
                self.model.fullscreen = !self.model.fullscreen;
                self.show(Some(key));
                vec![Effect::Fullscreen(self.model.fullscreen)]
            }
            "dev_money" => {
                self.model.dev_status = format!("Added \u{a3}{}.", settings::DEV_MONEY_GRANT);
                self.show(Some(key));
                vec![Effect::DevMoney]
            }
            "dev_unlock" => {
                self.model.dev_status = "Map unlocked.".into();
                self.show(Some(key));
                vec![Effect::DevUnlock]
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
            (View::Tune, k) => {
                let Some(i) = tuning::AXES.iter().position(|a| a.key == k) else { return vec![] };
                self.tune[i] = v;
                Effect::Tune(self.tune)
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

    /// Steps the card row's slide.
    pub fn glide_tick(&mut self, dt: f32) {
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

    pub fn roots(&self) -> Vec<NodeId> {
        self.page.iter().map(|p| p.root).chain(self.popup.iter().map(|p| p.0.root)).collect()
    }
}
