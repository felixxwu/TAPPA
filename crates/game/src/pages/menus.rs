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
use super::settings::{self, AccountModel, DeviceReport, Settings, SettingsModel, SettingsPage, TextKey};
use super::tune;
use crate::fitting::TUNE_AXES;
use crate::world_systems::run::game::RESTART_STAGE;
use super::wreck;
use super::menu_sound::MenuSound;
use super::spin::{Cue, Spin};
use ui::layout::{Kind, NodeId, Rect};
use ui::nav::{self, Action, Nav};
use ui::{theme, Tree};

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    ResetToRoad,
    Respawn,
    Master(f32),
    Music(f32),
    Effects(f32),
    Engine(f32),
    FfbScale(f32),
    FfbRetry,
    FfbWheelOff,
    FfbDamper(f32),
    FfbRumble(f32),
    FfbInvert(bool),
    Tune(String, f32),
    WheelLock(f32),
    PedalDeadzone(f32),
    WheelLinearity(f32),
    WheelConfig(String),
    Fps(i64),
    Fullscreen(bool),
    Landscape,
    RacingLine(i64),
    Mirror(bool),
    TrapFlash(bool),
    SteerAssist(bool),
    ManualGearbox(bool),
    Camera(i64),
    Scheme(i64),
    WipeProgress,
    Bindings(Value),
    PhotoMode,
    DevMoney,
    DevMode(bool),
    DevWeather(String),
    RunKey(String),
    QuitRun,
    OpenMap,
    DevTeleportAnywhere(bool),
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

const WHEEL_NOTCH_SCROLL: f32 = 100.0;
const SCROLL_DRAG_THRESHOLD: f32 = 8.0;

struct ScrollDrag {
    node: NodeId,
    start: f32,
    from: f32,
    moved: bool,
}

struct SliderDrag {
    key: String,
    track: Rect,
}

struct Drag {
    start: [f32; 2],
    row_x: f32,
    moved: bool,
}

struct Place {
    focus: Option<String>,
    scroll: Option<f32>,
}

pub struct Menus {
    pub tree: Tree,
    pub page: Option<Page>,
    pub pause: Pause,
    pub pause_model: PauseModel,
    pub settings: Settings,
    pub model: SettingsModel,
    pub tune: [f32; 4],
    pub tune_default: [f32; 4],
    pub tune_split: tune::Split,
    pub tune_aero: bool,
    pub glide: Option<Glide>,
    pub account: Driver,
    text_before: String,
    pub remap: Remap,
    run_page: Option<super::run::RunPage>,
    from_run: bool,
    left_scroll: Option<f32>,
    pub probe: Option<fn() -> Vec<DeviceReport>>,
    weathers: Vec<String>,
    capture: Option<(usize, usize)>,
    wheel: Option<(Wizard, String)>,
    busy: Option<Busy>,
    busy_until: f64,
    popup: Option<(Page, ConfirmSpec)>,
    under_popup: Option<Place>,
    view: View,
    drag: Option<Drag>,
    in_motion: Vec<(NodeId, [f32; 2])>,
    scroll: Option<ScrollDrag>,
    slider: Option<SliderDrag>,
    pressed: Option<NodeId>,
    pressed_again: bool,
    last_card: usize,
    spin: Option<Spin>,
    spun: u64,
    sounds: Vec<MenuSound>,
}

impl Default for Menus {
    fn default() -> Self {
        let mut pause = Pause::default();
        pause.set_armed(true);
        let mut m = Menus { pause_model: PauseModel::run(), run_page: None, from_run: false, left_scroll: None, probe: None, remap: Remap::default(), weathers: vec![], capture: None, wheel: None, busy: None, busy_until: 0.0, tree: Tree::new(), page: None, pause, settings: Settings::new(), model: SettingsModel::default(), tune: [0.0; 4], tune_default: [0.0; 4], tune_split: tune::Split::Hidden, tune_aero: true, glide: None, account: Driver::default(), text_before: String::new(), popup: None, under_popup: None, view: View::Pause, drag: None, in_motion: vec![], scroll: None, slider: None, pressed: None, pressed_again: false, last_card: 0, spin: None, spun: 0, sounds: vec![] };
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

const SONG_ABOVE_BAR: f32 = 30.0;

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
        self.pause.resume();
        self.from_run = false;
        self.popup = None;
        self.page = None;
        self.spin = None;
        self.stop_listening();
        self.release_pointer();
        self.in_motion.clear();
        self.tree = Tree { narrow: self.tree.narrow, short: self.tree.short, ..Tree::new() };
    }

    fn stop_listening(&mut self) {
        self.capture = None;
        self.model.capturing = None;
        self.wheel = None;
    }

    fn release_pointer(&mut self) {
        self.glide = None;
        self.drag = None;
        self.scroll = None;
        self.slider = None;
        self.pressed = None;
    }

    fn top(&self) -> Option<&Page> {
        self.popup.as_ref().map(|p| &p.0).or(self.page.as_ref())
    }

    fn show(&mut self, focus: Option<&str>) {
        self.in_motion.clear();
        self.tree = Tree { corner: self.tree.corner, narrow: self.tree.narrow, short: self.tree.short, ..Tree::new() };
        self.release_pointer();
        self.offer_spin();
        let page = match self.view {
            View::Pause => pause::build(&mut self.tree, &self.pause_model, &self.pause.return_card),
            View::PauseCar => pause::build_car(&mut self.tree, &self.pause_model, &self.pause.return_card),
            View::Settings => settings::build(&mut self.tree, self.settings.page, &self.model),
            View::Tune => tune::build(&mut self.tree, self.tune, self.tune_split, self.tune_aero),
            View::Wreck => wreck::build(&mut self.tree),
            View::Run => match &self.run_page {
                Some(p) => super::run::build_reels(&mut self.tree, p, self.spin.as_ref().map_or_else(Vec::new, |s| s.reels.clone())),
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
        self.page = Some(page);
        self.tree.editing = self.text_page_up();
        self.turn_reels();
    }

    fn offer_spin(&mut self) {
        let shown = self.run_page.as_ref().filter(|_| self.view == View::Run && self.popup.is_none());
        self.spin = self.spin.take().filter(|s| shown.is_some_and(|p| p.deal == s.deal));
        if let Some(p) = shown.filter(|p| p.deal != 0 && p.deal != self.spun) {
            self.spun = p.deal;
            self.spin = Some(Spin::new(p.deal, &p.entries, &p.reel));
        }
    }

    fn turn_reels(&mut self) {
        let (Some(spin), Some(page)) = (&self.spin, &self.page) else { return };
        spin.turn(&mut self.tree, &page.reels);
    }

    fn land(&mut self) -> bool {
        let Some(spin) = self.spin.take() else { return false };
        if !spin.done() {
            self.sounds.push(MenuSound::Reel(Cue::Clunk));
        }
        self.rebuild_in_place();
        true
    }

    pub fn spin_tick(&mut self, dt: f32) {
        let Some(spin) = &mut self.spin else { return };
        self.sounds.extend(spin.step(dt.min(0.1)).into_iter().map(MenuSound::Reel));
        if spin.done() {
            self.land();
        } else {
            self.turn_reels();
        }
    }

    pub fn spin_landed(&self) -> Option<usize> {
        self.spin.as_ref().map(Spin::landed)
    }

    pub fn code_typed(&mut self) {
        self.sounds.push(MenuSound::Move);
    }

    pub fn went_back(&mut self) {
        self.sounds.push(MenuSound::Back);
    }

    pub fn take_sounds(&mut self) -> Vec<MenuSound> {
        std::mem::take(&mut self.sounds)
    }

    fn refresh(&mut self, key: &str) {
        let y = self.scroll_y();
        self.show(Some(key));
        self.restore_scroll(y);
    }

    fn rebuild_in_place(&mut self) {
        let focus = self.top().and_then(|p| self.focused_key_on(p));
        let (y, typing) = (self.scroll_y(), self.is_typing());
        self.show(None);
        let again = focus.and_then(|k| self.top()?.node(&k)).filter(|&n| nav::is_focusable(&self.tree, n));
        if let Some(n) = again {
            nav::focus_grab(&mut self.tree, n);
            self.tree.editing = typing;
        }
        self.restore_scroll(y);
    }

    pub fn toggle(&mut self) -> Vec<Effect> {
        if self.is_open() {
            self.press(Action::Back)
        } else {
            self.open();
            self.sounds.push(MenuSound::Confirm);
            vec![]
        }
    }

    fn text_page(&self) -> Option<TextKey> {
        match self.settings.page {
            SettingsPage::Text(k) if self.is_open() && self.view == View::Settings => Some(k),
            _ => None,
        }
    }

    pub fn text_page_up(&self) -> bool {
        self.text_page().is_some() && self.popup.is_none()
    }

    pub fn typed_text(&self) -> Option<(TextKey, &str)> {
        let n = self.tree.focus.filter(|_| self.is_typing())?;
        let Kind::TextField { text, .. } = &self.tree.n(n).kind else { return None };
        Some((TextKey::of(&self.focused_key()?)?, text))
    }

    fn open_text_page(&mut self, k: TextKey) {
        self.text_before = self.model.account.text_mut(k).clone();
        self.settings.page = SettingsPage::Text(k);
        self.show(None);
        self.sounds.push(MenuSound::Confirm);
    }

    fn text_done(&mut self, k: TextKey) -> Vec<Effect> {
        self.text_before = self.model.account.text_mut(k).clone();
        self.back()
    }

    fn leave_text_field(&mut self, way: Action) -> Vec<Effect> {
        let field = self.tree.focus;
        self.tree.editing = false;
        let fx = self.press(way);
        self.tree.editing = self.tree.focus == field;
        fx
    }

    pub fn press(&mut self, a: Action) -> Vec<Effect> {
        if let Some(k) = self.text_page().filter(|_| self.is_typing()) {
            match a {
                Action::Accept => {
                    self.sounds.push(MenuSound::Confirm);
                    return self.text_done(k);
                }
                Action::Back => {
                    self.sounds.push(MenuSound::Back);
                    return self.back();
                }
                _ => return self.leave_text_field(a),
            }
        }
        if a == Action::Accept && self.model.touch && !self.is_typing() && self.popup.is_none() && self.view == View::Settings && self.settings.page == SettingsPage::Account {
            if let Some(k) = self.focused_key().and_then(|k| TextKey::of(&k)) {
                self.open_text_page(k);
                return vec![];
            }
        }
        if a == Action::Accept && self.is_typing() {
            self.tree.editing = false;
            self.sounds.push(MenuSound::Confirm);
            return vec![];
        }
        if self.land() {
            return vec![];
        }
        if let Some(fx) = self.step_press(a) {
            return fx;
        }
        self.note_card();
        let Some(root) = self.top().map(|p| p.root) else { return vec![] };
        let Some(n) = Nav::of(&self.tree, root) else { return vec![] };
        let was_on_card = self.on_card();
        let out = Nav::handle(&mut self.tree, n, a);
        let sound = self.top().and_then(|p| MenuSound::of(&self.tree, p, a, out));
        self.sounds.extend(sound);
        if let Some(page) = self.page.as_ref().filter(|_| !was_on_card && self.on_card()) {
            page.select_card(&mut self.tree, self.last_card);
        }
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
        let f = self.tree.focus.filter(|f| page.steps.iter().any(|s| s.0 == *f))?;
        let key_of_row = page.keys.iter().find(|(n, _)| *n == f).map(|(_, k)| k.clone());
        let way = match a {
            Action::Left => "-",
            Action::Right => "+",
            Action::Accept => {
                self.sounds.push(MenuSound::Blocked);
                return Some(vec![]);
            }
            _ => return None,
        };
        let key = format!("{}:{way}", key_of_row?);
        self.sounds.push(MenuSound::Slider);
        Some(self.page_key(&key))
    }

    fn on_card(&self) -> bool {
        self.page.as_ref().is_some_and(|p| p.selected_card(&self.tree).is_some())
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
                let left = self.settings.key();
                if let SettingsPage::Text(k) = self.settings.page {
                    *self.model.account.text_mut(k) = std::mem::take(&mut self.text_before);
                }
                if !self.settings.go_back(self.model.touch) {
                    self.pause.leave_settings();
                    self.view = if self.from_run { View::Run } else { View::Pause };
                    self.from_run = false;
                    if self.view == View::Run {
                        self.pause.in_settings = false;
                    }
                }
                self.show(Some(if self.view == View::Run { "settings" } else { &left }));
                if self.view == View::Run {
                    let scroll = self.left_scroll.take();
                    self.restore_scroll(scroll);
                }
                vec![]
            }
            View::Tune if self.from_run => {
                self.from_run = false;
                self.view = View::Run;
                self.show(Some(super::ready::TUNE));
                vec![]
            }
            View::Tune => {
                self.view = if pause::has_car_menu(&self.pause_model) { View::PauseCar } else { View::Pause };
                self.pause.return_card = pause::TUNE_CAR.into();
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

    pub fn wheel_setup_takes_button(&self, pressed: bool) -> bool {
        pressed && self.wheel_setup_active()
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
        let Some((w, _)) = &mut self.wheel else { return vec![] };
        let result = w.press(code);
        self.wheel_outcome(result)
    }

    pub fn wheel_key(&mut self, key: &str) -> Vec<Effect> {
        if key == "wheel_cancel" {
            self.wheel = None;
            self.answer_popup();
            return vec![];
        }
        let Some((w, _)) = &mut self.wheel else { return vec![] };
        let result = w.advance().map(Some);
        self.wheel_outcome(result)
    }

    fn wheel_outcome(&mut self, result: Result<Option<Step>, String>) -> Vec<Effect> {
        let Some((_, error)) = &mut self.wheel else { return vec![] };
        match result {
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

    fn popup_key(&mut self, key: &str) -> Vec<Effect> {
        if key.starts_with("wheel_") {
            return self.wheel_key(key);
        }
        self.answer_popup();
        let cmd = match key {
            "wipe" => {
                self.account.cmds.push(Cmd::Wipe);
                return vec![Effect::WipeProgress];
            }
            "wipe_failed" => {
                self.account.cmds.push(Cmd::Reboot);
                return self.close_effects();
            }
            "save_failing" => {
                self.account.save_warning_read = true;
                return vec![];
            }
            "ffb_retry" => {
                self.close();
                return vec![Effect::FfbRetry];
            }
            "ffb_wheel_off" => {
                self.close();
                return vec![Effect::FfbWheelOff];
            }
            confirm::RESTART_YES => {
                self.close();
                return vec![Effect::RunKey(RESTART_STAGE.into())];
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
        self.raise_popup(conflict::spec(s));
    }

    pub fn show_notice(&mut self, body: &str) {
        self.raise_popup(notice(body));
    }

    pub fn set_account(&mut self, a: AccountModel) {
        let a = AccountModel { email: self.model.account.email.clone(), code: self.model.account.code.clone(), ..a };
        if a == self.model.account {
            return;
        }
        self.model.account = a;
        if self.is_open() && self.view == View::Settings && self.settings.page == SettingsPage::Account {
            self.rebuild_in_place();
        }
    }

    pub fn highlighted_run_key(&self) -> Option<String> {
        self.focused_key().filter(|_| self.run_up())
    }

    fn focused_key(&self) -> Option<String> {
        self.focused_key_on(self.page.as_ref()?)
    }

    fn focused_key_on(&self, page: &Page) -> Option<String> {
        let f = self.tree.focus?;
        page.keys.iter().find(|(n, _)| *n == f).map(|(_, k)| k.clone())
    }

    pub fn is_typing(&self) -> bool {
        self.tree.is_text_editing()
    }

    fn edit_text(&mut self, f: impl FnOnce(&mut String)) {
        let (Some(n), Some(key)) = (self.tree.focus, self.focused_key()) else { return };
        let Some(k) = TextKey::of(&key) else { return };
        let field = self.model.account.text_mut(k);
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

    pub fn set_typed(&mut self, text: &str) {
        if self.is_typing() {
            self.edit_text(String::clear);
            self.type_text(text);
        }
    }

    pub fn type_text(&mut self, text: &str) {
        let flat = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
        self.edit_text(|s| s.extend(flat.chars().filter(|c| !c.is_control())));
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

    fn raise_popup(&mut self, spec: ConfirmSpec) {
        if !self.is_open() {
            self.open();
        }
        self.stop_listening();
        self.open_popup(spec);
    }

    fn open_popup(&mut self, spec: ConfirmSpec) {
        if self.popup.is_none() {
            self.under_popup = Some(Place { focus: self.focused_key(), scroll: self.scroll_y() });
        }
        self.popup = Some((Page::new(0), spec));
        self.show(None);
    }

    fn answer_popup(&mut self) {
        self.popup = None;
        let place = self.under_popup.take();
        self.show(place.as_ref().and_then(|p| p.focus.as_deref()));
        self.restore_scroll(place.and_then(|p| p.scroll));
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
            self.from_run = true;
            self.left_scroll = self.scroll_y();
            if let Some(p) = &mut self.run_page {
                p.selected = self.last_card;
            }
            self.settings.page = SettingsPage::List;
            self.view = View::Settings;
            self.show(None);
            return vec![];
        }
        if key == super::ready::TUNE {
            self.from_run = true;
            self.view = View::Tune;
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

    fn covers_run_screen(&self, id: &str) -> bool {
        let prompt = self.view == View::Run && self.popup.is_some();
        self.is_open() && self.run_page.as_ref().is_some_and(|p| p.id == id && (self.from_run || (prompt && p.confirm.is_none())))
    }

    pub fn open_run(&mut self, page: super::run::RunPage) {
        if page.confirm.is_none() && self.covers_run_screen(&page.id) {
            self.run_page = Some(page);
            return;
        }
        if self.is_open() && self.from_run && self.view == View::Settings && page.gear && page.confirm.is_none() {
            self.last_card = page.selected;
            self.left_scroll = None;
            self.run_page = Some(page);
            return;
        }
        let same = self.view == View::Run && self.is_open() && self.run_page.as_ref().is_some_and(|p| p.id == page.id);
        let keep = if same { self.page.as_ref().and_then(|p| p.selected_card(&self.tree)) } else { None };
        let keep_key = if same { self.focused_key() } else { None };
        let keep_scroll = if same { self.scroll_y() } else { None };
        if !same {
            self.last_card = page.selected;
        }
        self.pause.armed = true;
        self.pause.open = true;
        self.pause.in_settings = false;
        self.popup = None;
        self.under_popup = None;
        self.from_run = false;
        self.stop_listening();
        if let Some(spec) = page.confirm.clone() {
            self.popup = Some((Page::new(0), spec));
        }
        self.run_page = Some(page);
        if let (Some(i), Some(p)) = (keep, self.run_page.as_mut()) {
            p.selected = i.min(p.entries.len().saturating_sub(1));
        }
        self.view = View::Run;
        self.show(keep_key.as_deref());
        self.restore_scroll(keep_scroll);
    }

    fn scroll_y(&self) -> Option<f32> {
        self.scroll_node().filter(|_| !self.tree.reveal_due).map(|n| n.1)
    }

    fn restore_scroll(&mut self, y: Option<f32>) {
        if let (Some(y), Some((n, _))) = (y, self.scroll_node()) {
            self.set_scroll(n, y);
            self.tree.reveal_due = false;
        }
    }

    fn scroll_node(&self) -> Option<(NodeId, f32)> {
        let root = self.top()?.root;
        self.tree.descendants(root).into_iter().find_map(|i| match self.tree.n(i).kind {
            Kind::Scroll { scroll_y, .. } => Some((i, scroll_y)),
            _ => None,
        })
    }

    pub fn painted(&self) -> Option<(&super::run::RunPage, Rect)> {
        let page = self.run_page.as_ref().filter(|p| self.run_up() && p.painted())?;
        let area = self.page.as_ref()?.area?;
        Some((page, self.tree.n(area).rect))
    }

    pub fn shows_world(&self) -> bool {
        self.run_up() && self.run_page.as_ref().is_some_and(|p| p.ready.is_some() || p.flying())
    }

    pub fn shows_money(&self) -> bool {
        !(self.run_up() && self.run_page.as_ref().is_some_and(|p| p.tickets.is_some()))
    }

    pub fn popup_up(&self) -> bool {
        self.popup.is_some()
    }

    pub fn replay_up(&self) -> bool {
        self.run_up() && self.run_page.as_ref().is_some_and(|p| p.replay)
    }

    pub fn close_run(&mut self) {
        if self.is_open() && (self.view == View::Run || self.from_run) {
            self.close();
        }
    }

    pub fn over_run_page(&self) -> bool {
        self.is_open() && self.from_run
    }

    pub fn run_up(&self) -> bool {
        self.is_open() && self.view == View::Run && self.popup.is_none()
    }

    fn pause_car_key(&mut self, key: &str) -> Vec<Effect> {
        if key == pause::CAR_MENU {
            return self.back();
        }
        match key {
            pause::TUNE_CAR => self.open_tune(),
            k if self.pause_model.extras.iter().any(|e| e == k) => {
                self.close();
                vec![Effect::RunKey(k.into())]
            }
            _ => vec![],
        }
    }

    fn open_tune(&mut self) -> Vec<Effect> {
        self.view = View::Tune;
        self.show(None);
        vec![]
    }

    pub fn set_size(&mut self, [w, h]: [f32; 2]) {
        let narrow = w < pause::NARROW_BELOW;
        let tall = w < ui::layout::NARROW_BELOW;
        let turned = std::mem::replace(&mut self.tree.narrow, tall) != tall;
        let short = ui::layout::is_short([w, h]);
        let shortened = std::mem::replace(&mut self.tree.short, short) != short;
        let resized = std::mem::replace(&mut self.pause_model.narrow, narrow) != narrow && self.view == View::Pause;
        if (turned || shortened || resized) && self.is_open() {
            self.rebuild_in_place();
        }
    }

    pub fn song_spot(&self, text: [f32; 2], frame_w: f32) -> Option<[f32; 2]> {
        const CLEAR: f32 = 16.0;
        let page = self.page.as_ref()?;
        if page.stacked_footer {
            let top = self.tree.n(*page.rows.first()?).rect.y;
            return Some([((frame_w - text[0]) * 0.5).round(), (top - text[1] - 1.0).round()]);
        }
        let gap = self.tree.n(page.bar_gap?).rect;
        if gap.w < text[0] + 2.0 * CLEAR {
            return Some([((frame_w - text[0]) * 0.5).round(), (gap.y - SONG_ABOVE_BAR - text[1]).round()]);
        }
        let x = ((frame_w - text[0]) * 0.5).clamp(gap.x + CLEAR, gap.right() - CLEAR - text[0]);
        Some([x.round(), (gap.y + (gap.h - text[1]) * 0.5).round()])
    }

    fn pause_key(&mut self, key: &str) -> Vec<Effect> {
        match key {
            "Resume" => self.close_effects(),
            pause::TUNE_CAR => self.open_tune(),
            "Map" => {
                self.close();
                vec![Effect::OpenMap]
            }
            "Reset to road" => {
                self.close();
                vec![Effect::ResetToRoad]
            }
            "Quit run" => {
                self.close();
                vec![Effect::QuitRun]
            }
            RESTART_STAGE => {
                self.open_popup(confirm::restart_stage(self.pause_model.retries));
                vec![]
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
        self.refresh(key);
        true
    }

    pub fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn cancel_capture(&mut self) {
        if let Some((i, s)) = self.capture.take() {
            self.model.capturing = None;
            self.refresh(&format!("{}:{}", [SLOT_KEYBOARD, SLOT_CONTROLLER][s], settings::BINDINGS[i].0));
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
        self.sounds.push(MenuSound::Confirm);
        self.refresh_binds();
        self.refresh(&format!("{slot}:{}", settings::BINDINGS[i].0));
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
            (Some(b), true) if !b.showing() => self.busy = Some(Busy::cover(now)),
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
        self.raise_popup(confirm::ffb_failed(error));
        true
    }

    pub fn show_save_failing(&mut self) {
        if self.popup.is_none() && self.is_open() {
            self.raise_popup(super::account::save_failing());
        }
    }

    pub fn show_wipe_failed(&mut self) -> bool {
        if self.popup.is_some() {
            return false;
        }
        self.raise_popup(super::account::wipe_failed());
        true
    }

    pub fn busy_text(&self) -> (&'static str, &'static str) {
        if self.model.account.wiping { ("Wiping your progress…", "Clearing your cloud save…") } else { ("Syncing your progress…", "") }
    }

    pub fn busy_visible(&self) -> bool {
        self.busy.is_some()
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
                SettingsPage::RacingLine => {
                    self.model.racing_line = v;
                    Effect::RacingLine(v)
                }
                _ => {
                    self.model.scheme = v;
                    Effect::Scheme(v)
                }
            };
            self.refresh(key);
            return vec![fx];
        }
        match key {
            "wipe" => {
                self.open_popup(confirm::wipe_progress(&wipe_body(self.model.account.signed_in)));
                vec![]
            }
            "fullscreen" => {
                self.model.fullscreen = !self.model.fullscreen;
                self.refresh(key);
                vec![Effect::Fullscreen(self.model.fullscreen)]
            }
            "landscape" => vec![Effect::Landscape],
            "mirror" => {
                self.model.mirror = !self.model.mirror;
                self.refresh(key);
                vec![Effect::Mirror(self.model.mirror)]
            }
            "trap_flash" => {
                self.model.trap_flash = !self.model.trap_flash;
                self.refresh(key);
                vec![Effect::TrapFlash(self.model.trap_flash)]
            }
            "ffb_invert" if self.settings.page == SettingsPage::Wheel => {
                self.model.ffb_invert = !self.model.ffb_invert;
                self.refresh(key);
                vec![Effect::FfbInvert(self.model.ffb_invert)]
            }
            "steer_assist" => {
                self.model.steer_assist = !self.model.steer_assist;
                self.refresh(key);
                vec![Effect::SteerAssist(self.model.steer_assist)]
            }
            "manual_gearbox" if self.settings.page == SettingsPage::Controls => {
                self.model.manual_gearbox = !self.model.manual_gearbox;
                self.refresh(key);
                vec![Effect::ManualGearbox(self.model.manual_gearbox)]
            }
            "dev_money" => {
                self.model.dev_status = format!("Added {}.", ui::number::money(settings::DEV_MONEY_GRANT));
                self.refresh(key);
                vec![Effect::DevMoney]
            }
            "dev_weather" => {
                let ids: Vec<&str> = std::iter::once("").chain(self.weathers.iter().map(String::as_str)).collect();
                let now = if self.model.dev_weather == "Auto" { "" } else { self.model.dev_weather.as_str() };
                let at = ids.iter().position(|w| *w == now).unwrap_or(0);
                let next = ids[(at + 1) % ids.len()].to_string();
                self.model.dev_weather = if next.is_empty() { "Auto".into() } else { next.clone() };
                self.refresh(key);
                vec![Effect::DevWeather(next)]
            }
            "dev_mode" => {
                self.model.dev_mode = !self.model.dev_mode;
                self.refresh(key);
                vec![Effect::DevMode(self.model.dev_mode)]
            }
            "dev_teleport" => {
                self.model.dev_teleport_anywhere = !self.model.dev_teleport_anywhere;
                self.refresh(key);
                vec![Effect::DevTeleportAnywhere(self.model.dev_teleport_anywhere)]
            }
            "refresh_devices" if self.settings.page == SettingsPage::Devices => {
                self.refresh_devices();
                self.refresh(key);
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
            k if self.settings.open(k) => {
                if k == "devices" {
                    self.refresh_devices();
                }
                self.show(None);
                vec![]
            }
            "email" | "code" | "send_link" | "sign_in" | "sync" | "sign_out" | "delete" | "confirm_delete" | "cancel_delete" | "conflict" if self.settings.page == SettingsPage::Account => self.account_key(key),
            "done" => self.text_page().map_or_else(Vec::new, |k| self.text_done(k)),
            "reset_audio" if self.settings.page == SettingsPage::Audio => {
                let d = SettingsModel::default();
                (self.model.master, self.model.music, self.model.engine, self.model.effects) = (d.master, d.music, d.engine, d.effects);
                self.refresh(key);
                vec![Effect::Master(d.master), Effect::Music(d.music), Effect::Engine(d.engine), Effect::Effects(d.effects)]
            }
            "reset_bindings" if self.settings.page == SettingsPage::Bindings => {
                self.remap.reset_defaults();
                self.refresh_binds();
                self.refresh(key);
                vec![Effect::Bindings(bindings_to_json(&self.remap.bindings))]
            }
            k if self.settings.page == SettingsPage::Bindings && self.start_capture(k) => vec![],
            _ => vec![],
        }
    }

    fn tune_key(&mut self, key: &str) -> Vec<Effect> {
        match key {
            "back" => self.back(),
            tune::RESET => {
                self.tune = self.tune_default;
                self.refresh(key);
                TUNE_AXES.iter().zip(self.tune_default).map(|(a, v)| Effect::Tune(a.0.into(), v)).collect()
            }
            _ => vec![],
        }
    }

    fn set(&mut self, key: &str, v: f32) -> Vec<Effect> {
        if let (View::Tune, Some(i)) = (self.view, TUNE_AXES.iter().position(|a| a.0 == key)) {
            self.tune[i] = v;
            self.refresh(key);
            return vec![Effect::Tune(key.into(), v)];
        }
        let fx = match (self.view, key) {
            (View::Settings, "master") => {
                self.model.master = v;
                Effect::Master(v)
            }
            (View::Settings, "engine") => {
                self.model.engine = v;
                Effect::Engine(v)
            }
            (View::Settings, "effects") => {
                self.model.effects = v;
                Effect::Effects(v)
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
        self.refresh(key);
        vec![fx]
    }

    fn hit(&self, p: [f32; 2]) -> Option<NodeId> {
        let root = self.top()?.root;
        let t = &self.tree;
        let clipped = |i: NodeId| t.ancestors(i).any(|a| matches!(t.n(a).kind, Kind::Scroll { .. }) && !t.n(a).rect.contains(p));
        let touched = |reach: &dyn Fn(Rect) -> Rect| t.descendants(root).into_iter().rev().find(|&i| nav::is_focusable(t, i) && t.on_screen(i) && reach(t.n(i).rect).contains(p) && !clipped(i));
        touched(&|r| r).or_else(|| touched(&row_high))
    }

    pub fn pointer_down(&mut self, p: [f32; 2]) -> Vec<Effect> {
        if self.land() {
            return vec![];
        }
        self.cancel_capture();
        self.release_pointer();
        self.note_card();
        if self.popup.is_none() {
            let off_cards = self.hit(p).is_some() && self.page.as_ref().is_some_and(|pg| pg.card_at(&self.tree, p).is_none());
            if let Some(page) = self.page.as_ref().filter(|pg| pg.carousel.is_some() && !off_cards) {
                self.drag = Some(Drag { start: p, row_x: page.row_x(&self.tree), moved: false });
                return vec![];
            }
        }
        let hit = self.hit(p);
        let on_slider = hit.is_some_and(|n| matches!(self.tree.n(n).kind, Kind::Slider { .. }));
        if !on_slider {
            self.scroll = self.scroll_at(p);
        }
        let Some(n) = hit else { return vec![] };
        self.pressed_again = self.tree.focus == Some(n);
        self.tree.focus = Some(n);
        self.tree.editing &= self.text_page_up();
        if on_slider {
            self.slider = self.focused_key().map(|key| SliderDrag { key, track: self.tree.n(n).rect });
            let heard = self.sounds.len();
            let fx = self.slide_to(p);
            if self.sounds.len() == heard {
                self.sounds.push(MenuSound::Move);
            }
            return fx;
        }
        self.pressed = Some(n);
        vec![]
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

    pub fn wheel(&mut self, notches: f32) {
        if self.land() {
            return;
        }
        let Some(root) = self.top().map(|p| p.root) else { return };
        let Some(node) = self.tree.descendants(root).into_iter().find(|&i| matches!(self.tree.n(i).kind, Kind::Scroll { .. })) else { return };
        let Kind::Scroll { scroll_y, .. } = self.tree.n(node).kind else { return };
        self.set_scroll(node, scroll_y + notches * WHEEL_NOTCH_SCROLL);
    }

    fn slide_to(&mut self, p: [f32; 2]) -> Vec<Effect> {
        let Some(SliderDrag { key, track }) = self.slider.take() else { return vec![] };
        let Some(n) = self.page.as_ref().and_then(|pg| pg.node(&key)) else { return vec![] };
        let Kind::Slider { value, min, max, step, editable: true } = self.tree.n(n).kind else { return vec![] };
        let t = ((p[0] - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        let v = nav::slider_stop(min + (max - min) * t, min, max, step);
        let fx = if v == value {
            vec![]
        } else {
            self.sounds.push(MenuSound::Slider);
            self.set(&key, v)
        };
        self.slider = Some(SliderDrag { key, track });
        fx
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
        self.slide_to(p)
    }

    pub fn pointer_up(&mut self, p: [f32; 2]) -> Vec<Effect> {
        if let Some(d) = self.drag.take() {
            let Some(page) = &self.page else { return vec![] };
            let selected = page.selected_card(&self.tree);
            if d.moved {
                let x = page.row_x(&self.tree);
                page.end_drag(&mut self.tree, selected, x);
                self.glide = page.glide_from(&self.tree);
                if page.selected_card(&self.tree) != selected {
                    self.sounds.push(MenuSound::Move);
                }
                return vec![];
            }
            let Some(i) = page.card_at(&self.tree, p) else { return vec![] };
            if Some(i) == selected {
                return self.press(Action::Accept);
            }
            page.select_card(&mut self.tree, i);
            self.glide = page.glide_from(&self.tree);
            self.sounds.push(MenuSound::Move);
            return vec![];
        }
        self.scroll = None;
        self.slider = None;
        let Some(n) = self.pressed.take() else { return vec![] };
        if self.hit(p) == Some(n) && matches!(self.tree.n(n).kind, Kind::Button { .. } | Kind::TextField { .. }) {
            let page = self.top();
            let sides = page.and_then(|pg| pg.steps.iter().find(|s| s.0 == n)).map(|s| s.1);
            let side = sides.and_then(|s| s.iter().position(|&i| widened(self.tree.n(i).rect, STEP_REACH).contains(p)));
            if let Some(i) = side {
                return self.step_press([Action::Left, Action::Right][i]).unwrap_or_default();
            }
            if page.is_some_and(|pg| pg.rows.contains(&n)) && !self.pressed_again {
                self.sounds.push(MenuSound::Move);
                return vec![];
            }
            if sides.is_some() {
                return self.step_press(Action::Right).unwrap_or_default();
            }
            if self.text_page_up() && matches!(self.tree.n(n).kind, Kind::TextField { .. }) {
                self.tree.editing = true;
                return vec![];
            }
            return self.press(Action::Accept);
        }
        vec![]
    }

    pub fn glide_tick(&mut self, dt: f32) {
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

    fn moving_nodes(&self) -> Vec<NodeId> {
        let sliding = self.glide.is_some() || self.drag.as_ref().is_some_and(|d| d.moved);
        let row = self.page.as_ref().and_then(|p| p.carousel).filter(|_| sliding);
        let reels = self.page.iter().filter(|_| self.spin.is_some()).flat_map(|p| self.tree.descendants(p.root)).filter(|&n| matches!(self.tree.n(n).kind, Kind::Reel { .. }));
        let dragged = self.scroll.as_ref().filter(|d| d.moved).map(|d| d.node);
        row.into_iter().chain(reels.chain(dragged).flat_map(|n| self.tree.n(n).children.clone())).collect()
    }

    pub fn measure_speeds(&mut self, dt: f32) {
        let now: Vec<_> = self.moving_nodes().into_iter().map(|n| (n, [self.tree.n(n).rect.x, self.tree.n(n).rect.y])).collect();
        let last = std::mem::replace(&mut self.in_motion, now.clone());
        for &(n, _) in &last {
            self.tree.m(n).speed = [0.0; 2];
        }
        for (n, at) in now {
            if let Some((_, was)) = last.iter().find(|l| l.0 == n && dt > 0.0) {
                self.tree.m(n).speed = [(at[0] - was[0]) / dt, (at[1] - was[1]) / dt];
            }
        }
    }

    pub fn update(&mut self) {
        for i in 0..self.tree.navs.len() {
            Nav::update(&mut self.tree, i);
        }
    }

    pub fn roots(&self) -> Vec<NodeId> {
        self.page.iter().map(|p| p.root).chain(self.popup.iter().map(|p| p.0.root)).collect()
    }
}

const STEP_REACH: f32 = 8.0;

fn widened(r: Rect, by: f32) -> Rect {
    Rect::new(r.x - by, r.y - by, r.w + 2.0 * by, r.h + 2.0 * by)
}

fn row_high(r: Rect) -> Rect {
    let h = r.h.max(theme::MENU_ROW_H as f32);
    Rect { y: r.y - (h - r.h) * 0.5, h, ..r }
}
