//! The menu controller: which page is up (pause, settings, garage, a popup over any), and what each press on it does.

use super::common::{Glide, Intent, Page};
use super::confirm::{self, Action as PopupAction, ConfirmSpec};
use super::pause::{self, Pause, PauseEffect, PauseModel};
use crate::cloud::busy::Busy;
use crate::input::actions::Ev;
use crate::input::bindings::describe;
use crate::input::wheel::{Step, Wizard};
use crate::input::remap::{bindings_from_json, bindings_to_json, Remap, REBINDABLE, SLOT_CONTROLLER, SLOT_KEYBOARD};
use serde_json::Value;
use super::account::{self, Cmd, Driver};
use super::conflict;
use super::settings::{self, AccountModel, DeviceReport, Settings, SettingsModel, SettingsPage};
use super::tune;
use super::wreck;
use ui::layout::{Kind, NodeId};
use ui::nav::{self, Action, Nav};
use ui::Tree;

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    ResetToRoad,
    Respawn,
    Master(f32),
    Music(f32),
    FfbScale(f32),
    FfbRetry,
    FfbWheelOff,
    FfbDamper(f32),
    FfbRumble(f32),
    FfbInvert(bool),
    Tune(String, f32),
    WheelLock(f32),
    WheelDeadzone(f32),
    PedalDeadzone(f32),
    WheelLinearity(f32),
    WheelConfig(String),
    Fps(i64),
    Fullscreen(bool),
    RacingLine(bool),
    Mirror(bool),
    SteerAssist(bool),
    ManualGearbox(bool),
    Camera(i64),
    Scheme(i64),
    WipeProgress,
    Bindings(Value),
    PhotoMode,
    DevMoney,
    DevLevelUp,
    DevMode(bool),
    DevWeather(String),
    RunKey(String),
    QuitRun,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Pause,
    PauseCar,
    Settings,
    Tune,
    Wreck,
    Run,
}

const WHEEL_STEP: f32 = 60.0;
const SCROLL_DRAG_THRESHOLD: f32 = 8.0;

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
    pub pause_model: PauseModel,
    pub teleport: Option<super::teleport::MapView>,
    pub settings: Settings,
    pub model: SettingsModel,
    pub tune: [f32; 4],
    pub tune_default: [f32; 4],
    pub tune_split: tune::Split,
    pub glide: Option<Glide>,
    pub account: Driver,
    pub remap: Remap,
    run_page: Option<super::run::RunPage>,
    settings_from_run: bool,
    pub probe: Option<fn() -> Vec<DeviceReport>>,
    weathers: Vec<String>,
    capture: Option<(usize, usize)>,
    wheel: Option<(Wizard, String)>,
    busy: Option<Busy>,
    busy_until: f64,
    popup: Option<(Page, ConfirmSpec)>,
    view: View,
    drag: Option<Drag>,
    scroll: Option<ScrollDrag>,
    pressed: Option<NodeId>,
    pressed_again: bool,
    last_card: usize,
}

impl Default for Menus {
    fn default() -> Self {
        let mut pause = Pause::default();
        pause.set_armed(true);
        let mut m = Menus { pause_model: PauseModel::run(), teleport: None, run_page: None, settings_from_run: false, probe: None, remap: Remap::default(), weathers: vec![], capture: None, wheel: None, busy: None, busy_until: 0.0, tree: Tree::new(), page: None, pause, settings: Settings::new(), model: SettingsModel::default(), tune: [0.0; 4], tune_default: [0.0; 4], tune_split: tune::Split::Hidden, glide: None, account: Driver::default(), popup: None, view: View::Pause, drag: None, scroll: None, pressed: None, pressed_again: false, last_card: 0 };
        m.refresh_binds();
        m
    }
}

pub fn caret_visible(seconds: f64) -> bool {
    (seconds / 0.65) as u64 % 2 == 0
}

pub fn wipe_body(signed_in: bool) -> String {
    if signed_in { format!("{}\n\n{}", settings::RESET_WARNING, settings::CLOUD_WIPE_NOTE) } else { settings::RESET_WARNING.into() }
}

fn notice(body: &str) -> ConfirmSpec {
    ConfirmSpec { title: "Not available yet".into(), body: body.into(), stats: Vec::new(), actions: vec![PopupAction::new("OK", "ok")], default_index: 0, back_index: 0 }
}

impl Menus {
    pub fn is_open(&self) -> bool {
        self.pause.open
    }

    pub fn open(&mut self) {
        self.open_at("Resume");
    }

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

    fn top(&self) -> Option<&Page> {
        self.popup.as_ref().map(|p| &p.0).or(self.page.as_ref())
    }

    fn show(&mut self, focus: Option<&str>) {
        self.tree = Tree::new();
        self.glide = None;
        self.drag = None;
        self.scroll = None;
        self.pressed = None;
        let page = match self.view {
            View::Pause => pause::build(&mut self.tree, &self.pause_model, &self.pause.return_card),
            View::PauseCar => pause::build_car(&mut self.tree, &self.pause_model, &self.pause.return_card),
            View::Settings => settings::build(&mut self.tree, self.settings.page, &self.model),
            View::Tune => tune::build(&mut self.tree, self.tune, self.tune_split),
            View::Wreck => wreck::build(&mut self.tree),
            View::Run => match &self.run_page {
                Some(p) => super::run::build(&mut self.tree, p),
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
            if let Some(n) = page.node(k).filter(|&n| nav::is_focusable(&self.tree, n)) {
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

    pub fn toggle(&mut self) -> Vec<Effect> {
        if self.is_open() {
            self.press(Action::Back)
        } else {
            self.open();
            vec![]
        }
    }

    pub fn press(&mut self, a: Action) -> Vec<Effect> {
        if a == Action::Accept && self.is_typing() {
            self.tree.editing = false;
            return vec![];
        }
        if let Some(fx) = self.teleport_press(a) {
            return fx;
        }
        if let Some(fx) = self.step_press(a) {
            return fx;
        }
        self.note_card();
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

    fn step_press(&mut self, a: Action) -> Option<Vec<Effect>> {
        let page = self.top()?;
        let f = self.tree.focus.filter(|f| page.steps.contains(f))?;
        let code = page.codes.contains(&f);
        let way = match a {
            Action::Left => "-",
            Action::Right => "+",
            Action::Up if code => "up",
            Action::Down if code => "down",
            Action::Accept if code => "ok",
            Action::Accept => return Some(vec![]),
            _ => return None,
        };
        let key = page.keys.iter().find(|(n, _)| *n == f).map(|(_, k)| format!("{k}:{way}"))?;
        Some(self.page_key(&key))
    }

    fn note_card(&mut self) {
        if let Some(i) = self.page.as_ref().and_then(|p| p.selected_card(&self.tree)) {
            self.last_card = i;
        }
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
            View::PauseCar => {
                self.view = View::Pause;
                self.pause.return_card = pause::CAR_MENU.into();
                self.show(None);
                vec![]
            }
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
            View::Tune => {
                self.view = View::PauseCar;
                self.pause.return_card = "Tune car".into();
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

    pub fn start_wheel_setup(&mut self) {
        self.wheel = Some((Wizard::new(), String::new()));
        self.wheel_refresh();
    }

    pub fn wheel_setup_active(&self) -> bool {
        self.wheel.is_some()
    }

    pub fn wheel_axis(&mut self, code: &str, value: f32) {
        if let Some((w, _)) = &mut self.wheel {
            w.feed(code, value);
        }
    }

    fn wheel_refresh(&mut self) {
        let Some((w, error)) = &self.wheel else { return };
        let spec = confirm::wheel_step(w.step(), error);
        self.open_popup(spec);
    }

    fn wheel_settle(&mut self, step: Step) -> Vec<Effect> {
        if step != Step::Done {
            self.wheel_refresh();
            return vec![];
        }
        let json = self.wheel.take().map(|(w, _)| w.config().to_json()).unwrap_or_default();
        self.open_popup(confirm::wheel_done());
        vec![Effect::WheelConfig(json)]
    }

    pub fn wheel_press(&mut self, code: &str) -> Vec<Effect> {
        let Some((w, error)) = &mut self.wheel else { return vec![] };
        match w.press(code) {
            Ok(Some(step)) => {
                error.clear();
                self.wheel_settle(step)
            }
            Ok(None) => vec![],
            Err(why) => {
                *error = why;
                self.wheel_refresh();
                vec![]
            }
        }
    }

    pub fn wheel_key(&mut self, key: &str) -> Vec<Effect> {
        if key == "wheel_cancel" {
            self.wheel = None;
            self.popup = None;
            self.show(None);
            return vec![];
        }
        let Some((w, error)) = &mut self.wheel else { return vec![] };
        match w.advance() {
            Ok(step) => {
                error.clear();
                self.wheel_settle(step)
            }
            Err(why) => {
                *error = why;
                self.wheel_refresh();
                vec![]
            }
        }
    }

    fn popup_key(&mut self, key: &str) -> Vec<Effect> {
        if key.starts_with("wheel_") {
            return self.wheel_key(key);
        }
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
            "ffb_retry" => {
                self.close();
                return vec![Effect::FfbRetry];
            }
            "ffb_wheel_off" => {
                self.close();
                return vec![Effect::FfbWheelOff];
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

    pub fn show_conflict(&mut self, s: &conflict::Summary) {
        self.open();
        self.open_popup(conflict::spec(s));
    }

    pub fn show_notice(&mut self, body: &str) {
        self.open();
        self.open_popup(notice(body));
    }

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

    fn open_popup(&mut self, spec: ConfirmSpec) {
        self.popup = Some((Page::new(0), spec));
        self.show(None);
    }

    fn page_key(&mut self, key: &str) -> Vec<Effect> {
        match self.view {
            View::Pause => self.pause_key(key),
            View::PauseCar => self.pause_car_key(key),
            View::Settings => self.settings_key(key),
            View::Tune => self.tune_key(key),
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
        if key == crate::world_systems::run::game::FIT_PARTS {
            let card = self.run_page.as_ref().and_then(|p| p.entries.get(self.last_card)).map_or(String::new(), |e| e.key.clone());
            return vec![Effect::RunKey(format!("{key}:{card}"))];
        }
        let key = if key == "back" { self.run_page.as_ref().and_then(|p| p.back_key.clone()).unwrap_or_else(|| "back".into()) } else { key.to_string() };
        vec![Effect::RunKey(key)]
    }

    pub fn open_run(&mut self, page: super::run::RunPage) {
        let same = self.view == View::Run && self.is_open() && self.run_page.as_ref().is_some_and(|p| p.id == page.id);
        let keep = if same { self.page.as_ref().and_then(|p| p.selected_card(&self.tree)) } else { None };
        let keep_key = if same { self.focused_key() } else { None };
        let keep_scroll = if same && page.list { self.scroll_node().map(|n| n.1) } else { None };
        if !same {
            self.teleport = None;
            self.last_card = page.selected;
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
        if let (Some(y), Some((n, _))) = (keep_scroll, self.scroll_node()) {
            self.set_scroll(n, y);
        }
    }

    fn scroll_node(&self) -> Option<(NodeId, f32)> {
        let root = self.top()?.root;
        self.tree.descendants(root).into_iter().find_map(|i| match self.tree.n(i).kind {
            Kind::Scroll { scroll_y, .. } => Some((i, scroll_y)),
            _ => None,
        })
    }

    pub fn results(&self) -> Option<&super::results::Results> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.results.as_ref())
    }

    pub fn gift(&self) -> Option<&super::gift::Gift> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.gift.as_ref())
    }

    pub fn roadmap(&self) -> Option<&super::roadmap::Roadmap> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.roadmap.as_ref())
    }

    pub fn damage(&self) -> Option<&super::damage::DamageReport> {
        self.run_page.as_ref().filter(|_| self.run_up()).and_then(|p| p.damage.as_ref())
    }

    pub fn replay_up(&self) -> bool {
        self.run_up() && self.run_page.as_ref().is_some_and(|p| p.replay)
    }

    pub fn run_up(&self) -> bool {
        self.is_open() && self.view == View::Run && self.popup.is_none()
    }

    fn pause_car_key(&mut self, key: &str) -> Vec<Effect> {
        if key == pause::CAR_MENU {
            return self.back();
        }
        match key {
            "Tune car" => {
                self.view = View::Tune;
                self.show(None);
                vec![]
            }
            k if self.pause_model.extras.iter().any(|e| e == k) => {
                self.close();
                vec![Effect::RunKey(k.into())]
            }
            _ => vec![],
        }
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
            k if self.pause_model.extras.iter().any(|e| e == k) && !["Change car", "Upgrades"].contains(&k) => {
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
            "Car" => {
                self.view = View::PauseCar;
                self.pause.return_card = pause::CAR_MENU.into();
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

    pub fn set_bindings(&mut self, saved: &Value) {
        self.remap.bindings = bindings_from_json(saved);
        self.refresh_binds();
    }

    fn refresh_devices(&mut self) {
        let keyboard: Vec<String> = settings::BINDINGS.iter().enumerate().map(|(i, b)| format!("{}: {}", b.1, self.model.binds.get(i).map_or(b.2.split('|').next().unwrap_or(""), |k| k[0].as_str()))).collect();
        let mut list = vec![
            DeviceReport { name: "Keyboard".into(), lines: keyboard },
            DeviceReport { name: "Mouse".into(), lines: vec!["Pointer, buttons and scroll wheel work in menus.".into()] },
        ];
        if self.model.touch {
            list.push(DeviceReport { name: "Touch screen".into(), lines: vec!["Tap and drag.".into()] });
        }
        list.extend(self.probe.map_or(vec![], |p| p()));
        self.model.devices = list;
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

    pub fn set_weathers(&mut self, ids: Vec<String>, forced: &str) {
        self.weathers = ids;
        self.model.dev_weather = if forced.is_empty() { "Auto".into() } else { forced.to_string() };
    }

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

    pub fn dismiss_ffb_failed(&mut self) {
        if self.popup.as_ref().is_some_and(|p| p.1.actions.iter().any(|a| a.key == "ffb_retry")) {
            self.popup = None;
            self.close();
        }
    }

    pub fn show_ffb_failed(&mut self, error: &str) -> bool {
        if self.popup.is_some() {
            return false;
        }
        self.open();
        self.open_popup(confirm::ffb_failed(error));
        true
    }

    pub fn show_wipe_failed(&mut self) -> bool {
        if self.popup.is_some() {
            return false;
        }
        self.open();
        self.open_popup(super::account::wipe_failed());
        true
    }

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
                SettingsPage::FrameRate => {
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
            "mirror" => {
                self.model.mirror = !self.model.mirror;
                self.show(Some(key));
                vec![Effect::Mirror(self.model.mirror)]
            }
            "ffb_invert" if self.settings.page == SettingsPage::Wheel => {
                self.model.ffb_invert = !self.model.ffb_invert;
                self.show(Some(key));
                vec![Effect::FfbInvert(self.model.ffb_invert)]
            }
            "steer_assist" => {
                self.model.steer_assist = !self.model.steer_assist;
                self.show(Some(key));
                vec![Effect::SteerAssist(self.model.steer_assist)]
            }
            "manual_gearbox" if self.settings.page == SettingsPage::Controls => {
                self.model.manual_gearbox = !self.model.manual_gearbox;
                self.show(Some(key));
                vec![Effect::ManualGearbox(self.model.manual_gearbox)]
            }
            "dev_money" => {
                self.model.dev_status = format!("Added {}.", ui::number::money(settings::DEV_MONEY_GRANT));
                self.show(Some(key));
                vec![Effect::DevMoney]
            }
            "dev_level" => {
                self.model.dev_status = "Levelled up.".into();
                self.show(Some(key));
                vec![Effect::DevLevelUp]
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
            "controls" if self.settings.page == SettingsPage::List => {
                self.settings.open(key);
                self.show(None);
                vec![]
            }
            "frame_rate" if self.settings.page == SettingsPage::Display => {
                self.settings.open(key);
                self.show(None);
                vec![]
            }
            "bindings" | "wheel" | "devices" if self.settings.page == SettingsPage::Controls => {
                if key == "devices" {
                    self.refresh_devices();
                }
                self.settings.open(key);
                self.show(None);
                vec![]
            }
            "refresh_devices" if self.settings.page == SettingsPage::Devices => {
                self.refresh_devices();
                self.show(Some(key));
                vec![]
            }
            "info" => vec![],
            "wheel_setup" if self.settings.page == SettingsPage::Wheel => {
                self.start_wheel_setup();
                vec![]
            }
            k if self.settings.page == SettingsPage::Devices && k.starts_with("device:") => {
                self.settings.page = SettingsPage::Device(k["device:".len()..].parse().unwrap_or(0));
                self.show(None);
                vec![]
            }
            k if settings::CATEGORIES.iter().any(|(c, _)| *c == k) || k == "dev" => {
                self.settings.open(k);
                self.show(None);
                vec![]
            }
            "email" | "code" | "send_link" | "sign_in" | "sync" | "sign_out" | "delete" | "confirm_delete" | "cancel_delete" | "conflict" if self.settings.page == SettingsPage::Account => self.account_key(key),
            "reset_bindings" if self.settings.page == SettingsPage::Bindings => {
                self.remap.reset_defaults();
                self.refresh_binds();
                self.show(Some(key));
                vec![Effect::Bindings(bindings_to_json(&self.remap.bindings))]
            }
            k if self.settings.page == SettingsPage::Bindings && self.start_capture(k) => vec![],
            _ => self.notice("The dev actions are not built yet."),
        }
    }

    fn tune_key(&mut self, key: &str) -> Vec<Effect> {
        match key {
            "back" => self.back(),
            tune::RESET => {
                self.tune = self.tune_default;
                self.show(Some(key));
                tune::AXES.iter().zip(self.tune_default).map(|(a, v)| Effect::Tune(a.0.into(), v)).collect()
            }
            _ => vec![],
        }
    }

    fn set(&mut self, key: &str, v: f32) -> Vec<Effect> {
        if let (View::Tune, Some(i)) = (self.view, tune::AXES.iter().position(|a| a.0 == key)) {
            self.tune[i] = v;
            self.show(Some(key));
            return vec![Effect::Tune(key.into(), v)];
        }
        let fx = match (self.view, key) {
            (View::Settings, "master") => {
                self.model.master = v;
                Effect::Master(v)
            }
            (View::Settings, "ffb_rumble") => {
                self.model.ffb_rumble = v;
                Effect::FfbRumble(v)
            }
            (View::Settings, "ffb_damper") => {
                self.model.ffb_damper = v;
                Effect::FfbDamper(v)
            }
            (View::Settings, "wheel_lock") => {
                self.model.wheel_lock = v;
                Effect::WheelLock(v)
            }
            (View::Settings, "wheel_deadzone") => {
                self.model.wheel_deadzone = v;
                Effect::WheelDeadzone(v)
            }
            (View::Settings, "pedal_deadzone") => {
                self.model.pedal_deadzone = v;
                Effect::PedalDeadzone(v)
            }
            (View::Settings, "wheel_linearity") => {
                self.model.wheel_linearity = v;
                Effect::WheelLinearity(v)
            }
            (View::Settings, "ffb") => {
                self.model.ffb = v;
                Effect::FfbScale(v)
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

    fn hit(&self, p: [f32; 2]) -> Option<NodeId> {
        let root = self.top()?.root;
        let t = &self.tree;
        let clipped = |i: NodeId| t.ancestors(i).any(|a| matches!(t.n(a).kind, Kind::Scroll { .. }) && !t.n(a).rect.contains(p));
        t.descendants(root).into_iter().rev().find(|&i| nav::is_focusable(t, i) && t.on_screen(i) && t.n(i).rect.contains(p) && !clipped(i))
    }

    pub fn pointer_down(&mut self, p: [f32; 2]) -> Vec<Effect> {
        self.cancel_capture();
        self.drag = None;
        self.scroll = None;
        self.glide = None;
        self.pressed = None;
        self.note_card();
        if let Some(v) = self.teleport.as_mut().filter(|_| self.popup.is_none()) {
            let r = self.tree.n(v.area).rect;
            if r.contains(p) {
                v.drag = Some((p, v.centre, false));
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
        self.pressed_again = self.tree.focus == Some(n);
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

    pub fn wheel(&mut self, dy: f32) {
        if let Some(v) = self.teleport.as_mut().filter(|_| self.popup.is_none()) {
            let r = self.tree.n(v.area).rect;
            v.wheel(r, -dy.signum());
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

    pub fn pointer_up(&mut self, p: [f32; 2]) -> Vec<Effect> {
        if let Some(v) = self.teleport.as_mut() {
            if let Some((_, _, moved)) = v.drag.take() {
                if moved {
                    return vec![];
                }
                let r = self.tree.n(v.area).rect;
                let c = v.to_screen(r, v.cursor);
                if (p[0] - c[0]).hypot(p[1] - c[1]) <= super::teleport::TAP_PX {
                    return self.teleport_go();
                }
                v.cursor = v.to_world(r, p);
                return vec![];
            }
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
            let page = self.top();
            if page.is_some_and(|pg| pg.rows.contains(&n)) && !self.pressed_again {
                return vec![];
            }
            if page.is_some_and(|pg| pg.steps.contains(&n)) {
                return self.step_press(Action::Right).unwrap_or_default();
            }
            return self.press(Action::Accept);
        }
        vec![]
    }

    pub fn glide_tick(&mut self, dt: f32) {
        if let Some(v) = self.teleport.as_mut() {
            let r = self.tree.n(v.area).rect;
            v.tick(r, dt);
            return;
        }
        if let (None, None, Some(page)) = (&self.glide, &self.drag, &self.page) {
            page.sync_carousel(&mut self.tree);
        }
        let (Some(g), Some(page)) = (&mut self.glide, &self.page) else { return };
        let (x, done) = g.step(dt);
        page.set_row_x(&mut self.tree, x);
        if done {
            self.glide = None;
        }
    }

    pub fn update(&mut self) {
        for i in 0..self.tree.navs.len() {
            Nav::update(&mut self.tree, i);
        }
    }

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

    pub fn map_stick(&mut self, axis: usize, value: f32) -> bool {
        let Some(v) = self.teleport.as_mut() else { return false };
        v.stick[axis.min(2)] = value;
        true
    }

    pub fn roots(&self) -> Vec<NodeId> {
        self.page.iter().map(|p| p.root).chain(self.popup.iter().map(|p| p.0.root)).collect()
    }
}
