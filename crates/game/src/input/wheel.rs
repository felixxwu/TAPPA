//! A racing wheel as a driving input: raw axis readings become steering and pedal strengths.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const WHEEL_FILE: &str = "wheel.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PedalCal {
    pub code: String,
    pub released: f32,
    pub pressed: f32,
}

impl PedalCal {
    pub fn value(&self, raw: f32) -> f32 {
        let span = self.pressed - self.released;
        if span.abs() < 0.05 { 0.0 } else { ((raw - self.released) / span).clamp(0.0, 1.0) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SteerCal {
    pub code: String,
    pub left: f32,
    pub centre: f32,
    pub right: f32,
}

impl SteerCal {
    pub fn position(&self, raw: f32) -> f32 {
        let (end, sign) = if (raw - self.centre) * (self.right - self.centre) >= 0.0 { (self.right, 1.0) } else { (self.left, -1.0) };
        let span = (end - self.centre).abs();
        if span < 0.05 { 0.0 } else { sign * ((raw - self.centre).abs() / span).min(1.0) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheelButton {
    ShiftUp,
    ShiftDown,
    Nitrous,
    Accept,
    Back,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    Pause,
    Handbrake,
}

impl WheelButton {
    pub const ALL: [WheelButton; 10] = [
        WheelButton::ShiftUp,
        WheelButton::ShiftDown,
        WheelButton::Nitrous,
        WheelButton::Accept,
        WheelButton::Back,
        WheelButton::DPadUp,
        WheelButton::DPadDown,
        WheelButton::DPadLeft,
        WheelButton::DPadRight,
        WheelButton::Pause,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WheelButton::ShiftUp => "gear up",
            WheelButton::ShiftDown => "gear down",
            WheelButton::Nitrous => "nitrous",
            WheelButton::Accept => "A (accept)",
            WheelButton::Back => "B (back)",
            WheelButton::DPadUp => "d-pad up",
            WheelButton::DPadDown => "d-pad down",
            WheelButton::DPadLeft => "d-pad left",
            WheelButton::DPadRight => "d-pad right",
            WheelButton::Pause => "pause",
            WheelButton::Handbrake => "the handbrake",
        }
    }

    pub fn prompt(self) -> &'static str {
        match self {
            WheelButton::ShiftUp => "Press the GEAR UP button or paddle (Enter skips it).",
            WheelButton::ShiftDown => "Press the GEAR DOWN button or paddle (Enter skips it).",
            WheelButton::Nitrous => "Press the NITROUS button (Enter skips it).",
            WheelButton::Accept => "Press the A button, the one that accepts in menus (Enter skips it).",
            WheelButton::Back => "Press the B button, the one that goes back in menus (Enter skips it).",
            WheelButton::DPadUp => "Press D-PAD UP (Enter skips it).",
            WheelButton::DPadDown => "Press D-PAD DOWN (Enter skips it).",
            WheelButton::DPadLeft => "Press D-PAD LEFT (Enter skips it).",
            WheelButton::DPadRight => "Press D-PAD RIGHT (Enter skips it).",
            WheelButton::Pause => "Press the button that should open the PAUSE menu (Enter skips it).",
            WheelButton::Handbrake => Step::Handbrake.prompt(),
        }
    }

    fn after(self) -> Step {
        let i = Self::ALL.iter().position(|&b| b == self).map_or(Self::ALL.len(), |i| i + 1);
        Self::ALL.get(i).map_or(Step::Done, |&b| Step::Button(b))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ButtonBind {
    pub button: WheelButton,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WheelConfig {
    pub steer: Option<SteerCal>,
    pub throttle: Option<PedalCal>,
    pub brake: Option<PedalCal>,
    pub handbrake: Option<PedalCal>,
    pub clutch: Option<PedalCal>,
    pub buttons: Vec<ButtonBind>,
    pub lock_share: f32,
    pub deadzone: f32,
    pub linearity: f32,
}

impl Default for WheelConfig {
    fn default() -> Self {
        WheelConfig { steer: None, throttle: None, brake: None, handbrake: None, clutch: None, buttons: Vec::new(), lock_share: 1.0, deadzone: 0.0, linearity: 1.0 }
    }
}

impl WheelConfig {
    pub fn from_json(text: &str) -> Option<WheelConfig> {
        serde_json::from_str(text).ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

pub const DEFAULT_PEDAL_DEADZONE: f32 = 0.01;

pub fn apply_pedal_deadzone(value: f32, deadzone: f32) -> f32 {
    let dz = deadzone.clamp(0.0, 0.99);
    if value <= dz { 0.0 } else { ((value - dz) / (1.0 - dz)).min(1.0) }
}

pub fn front_grip_n(c: &config::Config) -> f64 {
    let n = c.f64("mass") * 9.81 * c.f64("weight_front") / 2.0;
    let mu = c.f64("wheel_friction_slip_front") * engine_sim::tire::load_factor(c.f64("tire_ref_pressure"), c.f64("tire_load_sensitivity"), n, c.f64("wheel_width_front"));
    2.0 * mu * n
}

pub fn grip_scale(c: &config::Config) -> f64 {
    let grip = front_grip_n(c);
    if grip <= 0.0 { 1.0 } else { (c.f64("ffb_grip_ref_n") / grip).clamp(0.25, 4.0) }
}

pub fn fitted_grip_scale(game: &crate::Game) -> f64 {
    grip_scale(&game.fitted)
}

fn without_device(code: &str) -> &str {
    code.split_once('@').map_or(code, |(control, _)| control)
}

#[derive(Default)]
pub struct Wheel {
    pub config: WheelConfig,
    pub disabled: bool,
    raw: HashMap<String, f32>,
    sources: HashMap<String, usize>,
}

impl Wheel {
    pub fn new(config: WheelConfig) -> Self {
        Wheel { config, disabled: false, raw: HashMap::new(), sources: HashMap::new() }
    }

    pub fn feed(&mut self, code: &str, value: f32) {
        self.raw.insert(code.to_string(), value);
    }

    pub fn feed_from(&mut self, pad: usize, code: &str, value: f32) {
        for name in [without_device(code), code] {
            self.feed(name, value);
            self.sources.insert(name.to_string(), pad);
        }
    }

    pub fn unplugged(&mut self, pad: usize) {
        self.raw.retain(|code, _| self.sources.get(code) != Some(&pad));
    }

    pub fn active(&self) -> bool {
        !self.disabled && self.config.steer.as_ref().is_some_and(|s| self.raw.contains_key(&s.code))
    }

    fn steer_read_from(&self, pad: usize) -> Option<&SteerCal> {
        self.config.steer.as_ref().filter(|s| self.raw.contains_key(&s.code) && self.sources.get(&s.code) == Some(&pad))
    }

    pub fn is_on(&self, pad: usize) -> bool {
        self.steer_read_from(pad).is_some()
    }

    pub fn has_separate_part(&self, wheel_pad: usize, code: &str) -> bool {
        let c = &self.config;
        let Some(steer) = self.steer_read_from(wheel_pad) else { return false };
        let device = |code: &str| code.split_once('@').map(|(_, device)| device.to_string());
        let mut parts = [&c.throttle, &c.brake, &c.clutch, &c.handbrake].into_iter().flatten().map(|p| &p.code).chain(c.buttons.iter().map(|b| &b.code));
        device(code).is_some_and(|d| Some(d) != device(&steer.code)) && parts.any(|part| part == code)
    }

    pub fn steer(&self) -> f32 {
        if self.disabled {
            return 0.0;
        }
        let Some(s) = &self.config.steer else { return 0.0 };
        let Some(&raw) = self.raw.get(&s.code) else { return 0.0 };
        let c = &self.config;
        let p = (s.position(raw) / c.lock_share.clamp(0.1, 1.0)).clamp(-1.0, 1.0);
        p.signum() * apply_pedal_deadzone(p.abs(), c.deadzone).powf(c.linearity.max(0.1))
    }

    fn pedal(&self, cal: &Option<PedalCal>) -> f32 {
        if self.disabled {
            return 0.0;
        }
        cal.as_ref().and_then(|p| self.raw.get(&p.code).map(|&r| p.value(r))).unwrap_or(0.0)
    }

    pub fn handbrake(&self) -> bool {
        let button = self.config.buttons.iter().any(|b| b.button == WheelButton::Handbrake && self.raw.get(&b.code).is_some_and(|&v| v > 0.5));
        !self.disabled && (button || self.pedal(&self.config.handbrake) > HANDBRAKE_ON)
    }

    pub fn button_for(&self, code: &str, pressed: bool) -> Option<WheelButton> {
        if self.disabled && pressed {
            return None;
        }
        self.config.buttons.iter().find(|b| b.code == code || b.code == without_device(code)).map(|b| b.button)
    }

    pub fn clutch(&self) -> f32 {
        self.pedal(&self.config.clutch)
    }

    pub fn throttle(&self) -> f32 {
        self.pedal(&self.config.throttle)
    }

    pub fn brake(&self) -> f32 {
        self.pedal(&self.config.brake)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Rest,
    Left,
    Right,
    Throttle,
    Brake,
    Handbrake,
    Clutch,
    Button(WheelButton),
    Done,
}

impl Step {
    pub fn prompt(self) -> &'static str {
        match self {
            Step::Rest => "Wiggle the wheel and press each pedal once so each reports, then let go of everything (hands and feet off) and press Enter.",
            Step::Left => "Turn the wheel all the way LEFT and hold it there, then press Enter.",
            Step::Right => "Turn the wheel all the way RIGHT and hold it there, then press Enter.",
            Step::Throttle => "Press the THROTTLE pedal flat down and hold it, then press Enter.",
            Step::Brake => "Press the BRAKE pedal flat down and hold it, then press Enter.",
            Step::Handbrake => "HANDBRAKE: if it is a lever, pull it fully, hold it and press Enter. If it is a button, just press it. (Enter with nothing held skips it.)",
            Step::Clutch => "CLUTCH: if you have a clutch pedal, press it flat down, hold it and press Enter. (Enter with nothing held skips it.)",
            Step::Button(b) => b.prompt(),
            Step::Done => "Done.",
        }
    }
}

pub struct Wizard {
    step: Step,
    latest: HashMap<String, f32>,
    rest: HashMap<String, f32>,
    config: WheelConfig,
}

impl Default for Wizard {
    fn default() -> Self {
        Self::new()
    }
}

impl Wizard {
    pub fn new() -> Self {
        Wizard { step: Step::Rest, latest: HashMap::new(), rest: HashMap::new(), config: WheelConfig::default() }
    }

    pub fn step(&self) -> Step {
        self.step
    }

    pub fn feed(&mut self, code: &str, value: f32) {
        let wheel_centre_still_needed = matches!(self.step, Step::Rest | Step::Left | Step::Right);
        if !wheel_centre_still_needed {
            self.rest.entry(code.to_string()).or_insert(value);
        }
        self.latest.insert(code.to_string(), value);
    }

    pub fn config(&self) -> &WheelConfig {
        &self.config
    }

    pub fn press(&mut self, code: &str) -> Result<Option<Step>, String> {
        let (button, next) = match self.step {
            Step::Button(b) => (b, b.after()),
            Step::Handbrake if self.moved(&self.driving_codes()).is_some() => return Err("A lever is moving: hold it fully pulled and press Enter.".into()),
            Step::Handbrake => (WheelButton::Handbrake, Step::Clutch),
            _ => return Ok(None),
        };
        if let Some(used) = self.config.buttons.iter().find(|x| x.code == code) {
            return Err(format!("That button is already used for {}: press a different one.", used.button.label()));
        }
        if self.driving_codes().contains(&code) {
            return Err("That input is the wheel or a pedal: press a button instead.".into());
        }
        self.config.buttons.push(ButtonBind { button, code: code.to_string() });
        self.step = next;
        Ok(Some(self.step))
    }

    fn driving_codes(&self) -> Vec<&str> {
        let c = &self.config;
        c.steer.iter().map(|s| s.code.as_str()).chain(c.throttle.iter().chain(&c.brake).chain(&c.handbrake).chain(&c.clutch).map(|p| p.code.as_str())).collect()
    }

    fn moved(&self, skip: &[&str]) -> Option<(String, f32, f32)> {
        self.latest
            .iter()
            .filter(|(c, _)| !skip.contains(&c.as_str()))
            .filter_map(|(c, &now)| self.rest.get(c).map(|&r| (c.clone(), r, now)))
            .max_by(|a, b| (a.2 - a.1).abs().total_cmp(&(b.2 - b.1).abs()))
            .filter(|(_, r, now)| (now - r).abs() >= 0.2)
    }

    pub fn advance(&mut self) -> Result<Step, String> {
        match self.step {
            Step::Rest => {
                if self.latest.is_empty() {
                    return Err("No axis has reported anything yet: wiggle the wheel and pedals once, then try again.".into());
                }
                self.rest = self.latest.clone();
                self.step = Step::Left;
            }
            Step::Left => {
                let (code, rest, now) = self.moved(&[]).ok_or("No axis moved: turn the wheel further.")?;
                self.config.steer = Some(SteerCal { code, left: now, centre: rest, right: rest });
                self.step = Step::Right;
            }
            Step::Right => {
                let steer = self.config.steer.as_ref().ok_or("Turn the wheel left first.")?.code.clone();
                let now = *self.latest.get(&steer).ok_or("The wheel stopped reporting.")?;
                let s = self.config.steer.as_mut().ok_or("Turn the wheel left first.")?;
                if (now - s.centre) * (s.left - s.centre) >= 0.0 || (now - s.centre).abs() < 0.2 {
                    return Err("The wheel is not turned right of centre: turn it all the way right.".into());
                }
                s.right = now;
                self.step = Step::Throttle;
            }
            Step::Throttle => {
                let steer = self.config.steer.as_ref().map(|s| s.code.clone()).unwrap_or_default();
                let (code, rest, now) = self.moved(&[&steer]).ok_or("No pedal moved: press the throttle flat down.")?;
                self.config.throttle = Some(PedalCal { code, released: rest, pressed: now });
                self.step = Step::Brake;
            }
            Step::Brake => {
                let steer = self.config.steer.as_ref().map(|s| s.code.clone()).unwrap_or_default();
                let throttle = self.config.throttle.as_ref().map(|p| p.code.clone()).unwrap_or_default();
                let (code, rest, now) = self.moved(&[&steer, &throttle]).ok_or("No second pedal moved: press the brake flat down.")?;
                self.config.brake = Some(PedalCal { code, released: rest, pressed: now });
                self.step = Step::Handbrake;
            }
            Step::Handbrake => {
                let pulled = self.moved(&self.driving_codes());
                self.config.handbrake = pulled.map(|(code, rest, now)| PedalCal { code, released: rest, pressed: now });
                self.step = Step::Clutch;
            }
            Step::Clutch => {
                let pressed = self.moved(&self.driving_codes());
                self.config.clutch = pressed.map(|(code, rest, now)| PedalCal { code, released: rest, pressed: now });
                self.step = Step::Button(WheelButton::ALL[0]);
            }
            Step::Button(b) => self.step = b.after(),
            Step::Done => {}
        }
        Ok(self.step)
    }
}

pub const HANDBRAKE_ON: f32 = 0.3;
pub const SCRIPT_STEER: &str = "script:steer";
pub const SCRIPT_THROTTLE: &str = "script:throttle";
pub const SCRIPT_BRAKE: &str = "script:brake";
pub const SCRIPT_SECONDS: f64 = 30.0;

pub fn script_config() -> WheelConfig {
    let pedal = |code: &str| Some(PedalCal { code: code.into(), released: -1.0, pressed: 1.0 });
    WheelConfig { steer: Some(SteerCal { code: SCRIPT_STEER.into(), left: -1.0, centre: 0.0, right: 1.0 }), throttle: pedal(SCRIPT_THROTTLE), brake: pedal(SCRIPT_BRAKE), ..WheelConfig::default() }
}

pub fn script_drive(t_s: f64) -> (f32, f32, f32) {
    let sine = |hz: f64, amp: f64| (amp * (t_s * hz * std::f64::consts::TAU).sin()) as f32;
    match t_s {
        t if t < 5.0 => (0.0, 1.0, 0.0),
        t if t < 11.0 => (sine(0.15, 0.4), 0.6, 0.0),
        t if t < 15.0 => (0.8, 0.5, 0.0),
        t if t < 18.0 => (-0.8, 0.5, 0.0),
        t if t < 21.0 => (0.0, 0.0, 1.0),
        t if t < 27.0 => (sine(0.4, 0.5), 0.7, 0.0),
        _ => (0.0, 0.0, 0.0),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FeelIn {
    pub rack_nm: f64,
    pub full_nm: f64,
    pub gain: f64,
    pub live: bool,
    pub dt_s: f32,
    pub speed_kmh: f64,
    pub centre_spring: f64,
    pub centre_fade_kmh: f64,
    pub damper: f64,
    pub smoothing_s: f64,
    pub finishing: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfbGates {
    pub wheel_active: bool,
    pub menu_up: bool,
    pub paused: bool,
    pub replaying: bool,
    pub spectating: bool,
    pub loading: bool,
}

pub fn ffb_live(g: FfbGates) -> bool {
    g.wheel_active && !g.menu_up && !g.paused && !g.replaying && !g.spectating && !g.loading
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FeelOut {
    pub force: f32,
    pub spring: f32,
    pub damper: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Feel {
    fade: f32,
    smooth: f32,
}

impl Feel {
    pub const FADE_IN_S: f32 = 1.0;
    pub const FADE_OUT_S: f32 = 0.5;

    pub fn fade(&self) -> f32 {
        self.fade
    }

    pub fn smoothed(&self) -> f32 {
        self.smooth
    }

    pub fn step(&mut self, i: FeelIn) -> FeelOut {
        self.fade = match (i.live, i.finishing) {
            (false, _) => 0.0,
            (true, true) => (self.fade - i.dt_s / Self::FADE_OUT_S).max(0.0),
            (true, false) => (self.fade + i.dt_s / Self::FADE_IN_S).min(1.0),
        };
        let target = if i.full_nm > 0.0 && i.live { -(i.rack_nm / i.full_nm * i.gain) as f32 } else { 0.0 };
        let alpha = if i.smoothing_s > 0.0 { 1.0 - (-(i.dt_s as f64) / i.smoothing_s).exp() as f32 } else { 1.0 };
        self.smooth += (target - self.smooth) * alpha;
        let spring = if i.centre_fade_kmh > 0.0 { i.centre_spring * (1.0 - i.speed_kmh / i.centre_fade_kmh).clamp(0.0, 1.0) } else { 0.0 };
        FeelOut { force: self.smooth.tanh() * self.fade, spring: spring.clamp(0.0, 1.0) as f32, damper: i.damper.clamp(0.0, 1.0) as f32 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cal() -> WheelConfig {
        WheelConfig {
            steer: Some(SteerCal { code: "s".into(), left: -1.0, centre: 0.0, right: 1.0 }),
            throttle: Some(PedalCal { code: "t".into(), released: 1.0, pressed: -1.0 }),
            brake: Some(PedalCal { code: "b".into(), released: -1.0, pressed: 1.0 }),
            ..WheelConfig::default()
        }
    }

    #[test]
    fn steering_runs_from_full_left_to_full_right_and_is_zero_at_the_centre() {
        let mut w = Wheel::new(cal());
        for (raw, want) in [(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0)] {
            w.feed("s", raw);
            assert!((w.steer() - want).abs() < 1e-5, "{raw} -> {}", w.steer());
        }
        w.feed("s", 0.5);
        assert!(w.steer() > 0.0);
        w.feed("s", -0.5);
        assert!(w.steer() < 0.0, "left of centre steers left");
    }

    #[test]
    fn steering_grows_with_the_wheel_angle_and_stays_in_range() {
        let mut w = Wheel::new(cal());
        let mut last = -2.0;
        for i in -20..=20 {
            w.feed("s", i as f32 / 10.0);
            let v = w.steer();
            assert!((-1.0..=1.0).contains(&v));
            assert!(v >= last, "never goes back down as the wheel turns right");
            last = v;
        }
    }

    #[test]
    fn an_off_centre_wheel_and_unequal_ranges_still_reach_full_lock_each_way() {
        let c = WheelConfig { steer: Some(SteerCal { code: "s".into(), left: 0.1, centre: 0.4, right: 0.9 }), ..WheelConfig::default() };
        let mut w = Wheel::new(c);
        w.feed("s", 0.1);
        assert!((w.steer() + 1.0).abs() < 1e-5);
        w.feed("s", 0.9);
        assert!((w.steer() - 1.0).abs() < 1e-5);
        w.feed("s", 0.4);
        assert_eq!(w.steer(), 0.0);
    }

    #[test]
    fn pedals_read_zero_released_one_down_whichever_way_the_axis_runs() {
        let mut w = Wheel::new(cal());
        w.feed("t", 1.0);
        w.feed("b", -1.0);
        assert_eq!((w.throttle(), w.brake()), (0.0, 0.0));
        w.feed("t", -1.0);
        w.feed("b", 1.0);
        assert_eq!((w.throttle(), w.brake()), (1.0, 1.0));
        w.feed("t", 0.0);
        assert!((w.throttle() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn pedal_deadzone_zeroes_small_readings_and_keeps_full_pedal_at_one() {
        for dz in [0.0, 0.01, 0.1] {
            assert_eq!(apply_pedal_deadzone(0.0, dz), 0.0);
            assert_eq!(apply_pedal_deadzone(dz, dz), 0.0, "inside the deadzone");
            assert!((apply_pedal_deadzone(1.0, dz) - 1.0).abs() < 1e-6, "the deadzone does not cost the full pedal");
            assert!(apply_pedal_deadzone(0.5, dz) > 0.0);
        }
        assert!((apply_pedal_deadzone(0.55, 0.1) - 0.5).abs() < 1e-6);
        assert_eq!(apply_pedal_deadzone(0.3, 0.0), 0.3);
    }

    #[test]
    fn deadzone_lock_share_and_linearity_shape_the_steering() {
        let mut c = cal();
        c.deadzone = 0.1;
        let mut w = Wheel::new(c.clone());
        w.feed("s", 0.05);
        assert_eq!(w.steer(), 0.0, "inside the deadzone");
        w.feed("s", 1.0);
        assert!((w.steer() - 1.0).abs() < 1e-5, "the deadzone does not cost the full lock");
        c.deadzone = 0.0;
        c.lock_share = 0.5;
        let mut w = Wheel::new(c.clone());
        w.feed("s", 0.5);
        assert!((w.steer() - 1.0).abs() < 1e-5, "half the turn is full lock");
        c.lock_share = 1.0;
        c.linearity = 2.0;
        let mut w = Wheel::new(c);
        w.feed("s", 0.5);
        assert!(w.steer() < 0.5 && w.steer() > 0.0, "a curve softens the middle");
    }

    #[test]
    fn the_wheel_is_active_only_after_it_has_reported() {
        let mut w = Wheel::new(cal());
        assert!(!w.active());
        w.feed("t", 1.0);
        assert!(!w.active(), "a pedal alone is not the wheel");
        w.feed("s", 0.0);
        assert!(w.active());
        assert!(!Wheel::default().active(), "no calibration, never active");
    }

    #[test]
    fn unplugging_a_device_drops_its_readings_and_leaves_the_others() {
        let mut w = Wheel::new(cal());
        w.feed_from(1, "s", 1.0);
        w.feed_from(1, "t", -1.0);
        w.feed_from(2, "b", 1.0);
        w.unplugged(7);
        assert_eq!((w.active(), w.throttle()), (true, 1.0), "another controller going away changes nothing");
        w.unplugged(1);
        assert!(!w.active(), "the keyboard and pad steer again");
        assert_eq!((w.steer(), w.throttle(), w.brake()), (0.0, 0.0, 1.0), "separate pedals keep working");
        w.feed_from(1, "s", 1.0);
        assert!(w.active(), "plugged back in");
    }

    #[test]
    fn a_gamepad_whose_stick_has_the_same_axis_code_is_not_taken_for_the_wheel() {
        let steer = SteerCal { code: "x@wheel".into(), left: -1.0, centre: 0.0, right: 1.0 };
        let c = WheelConfig { steer: Some(steer), buttons: vec![ButtonBind { button: WheelButton::Back, code: "1@wheel".into() }], ..WheelConfig::default() };
        let mut w = Wheel::new(c);
        w.feed_from(2, "x@gamepad", 1.0);
        assert!(!w.active(), "a stick alone does not switch the wheel on");
        w.feed_from(1, "x@wheel", -0.5);
        w.feed_from(2, "x@gamepad", 1.0);
        assert_eq!(w.steer(), -0.5);
        assert_eq!((w.button_for("1@gamepad", true), w.button_for("1@wheel", true)), (None, Some(WheelButton::Back)));
    }

    #[test]
    fn a_calibration_saved_without_device_names_still_works() {
        let mut c = cal();
        c.buttons = vec![ButtonBind { button: WheelButton::Back, code: "1".into() }, ButtonBind { button: WheelButton::Handbrake, code: "2".into() }];
        let mut w = Wheel::new(c);
        w.feed_from(1, "s@wheel", 0.5);
        w.feed_from(1, "2@wheel", 1.0);
        assert_eq!((w.steer(), w.handbrake()), (0.5, true));
        assert_eq!(w.button_for("1@wheel", true), Some(WheelButton::Back));
        w.unplugged(1);
        assert!(!w.active() && !w.handbrake());
    }

    #[test]
    fn the_wizard_tells_separate_pedals_from_a_wheel_with_the_same_axis_codes() {
        let mut z = Wizard::new();
        for (c, v) in [("x@wheel", 0.0), ("x@pedals", -1.0), ("y@pedals", -1.0)] {
            z.feed(c, v);
        }
        z.advance().unwrap();
        for (c, v) in [("x@wheel", -0.9), ("x@wheel", 0.9), ("x@pedals", 1.0), ("y@pedals", 1.0)] {
            z.feed(c, v);
            z.advance().unwrap();
        }
        let c = z.config();
        let codes = (&c.steer.as_ref().unwrap().code, &c.throttle.as_ref().unwrap().code, &c.brake.as_ref().unwrap().code);
        assert_eq!((codes.0.as_str(), codes.1.as_str(), codes.2.as_str()), ("x@wheel", "x@pedals", "y@pedals"));
    }

    fn grip_scale_with(edit: impl Fn(&mut config::Config)) -> f64 {
        let mut c = config::Config::defaults();
        edit(&mut c);
        grip_scale(&c)
    }

    #[test]
    fn more_front_grip_means_less_wheel_force() {
        let base = grip_scale_with(|_| {});
        for (key, factor) in [("wheel_friction_slip_front", 1.3), ("wheel_width_front", 1.4), ("mass", 1.4), ("weight_front", 1.3)] {
            let scaled = grip_scale_with(|c| c.set_num(key, c.f64(key) * factor).unwrap());
            assert!(scaled < base, "{key} up: {scaled} vs {base}");
        }
    }

    #[test]
    fn the_grip_scale_is_bounded_so_no_car_goes_silent_or_violent() {
        let tiny = grip_scale_with(|c| c.set_num("mass", 1.0).unwrap());
        let huge = grip_scale_with(|c| c.set_num("mass", 1e9).unwrap());
        assert!((0.25..=4.0).contains(&tiny) && (0.25..=4.0).contains(&huge));
    }

    #[test]
    fn a_disabled_wheel_is_never_active() {
        let mut w = Wheel::new(script_config());
        w.feed(SCRIPT_STEER, 0.5);
        assert!(w.active());
        w.disabled = true;
        assert!(!w.active());
    }

    #[test]
    fn a_disabled_wheel_gives_no_steering_or_pedals() {
        let mut w = Wheel::new(cal());
        w.feed("s", 1.0);
        w.feed("t", -1.0);
        w.feed("b", 1.0);
        assert_eq!((w.steer(), w.throttle(), w.brake()), (1.0, 1.0, 1.0));
        w.disabled = true;
        assert_eq!((w.steer(), w.throttle(), w.brake()), (0.0, 0.0, 0.0));
    }

    #[test]
    fn a_config_round_trips_through_json_and_a_bad_file_is_ignored() {
        let c = cal();
        assert_eq!(WheelConfig::from_json(&c.to_json()), Some(c));
        assert_eq!(WheelConfig::from_json("not json"), None);
        assert!(WheelConfig::from_json("{}").is_some(), "missing fields take their defaults");
    }

    fn run_wizard(moves: &[(Step, &[(&str, f32)])]) -> Wizard {
        let mut z = Wizard::new();
        for (c, v) in [("s", 0.0), ("t", 1.0), ("b", -1.0), ("noise", 0.3)] {
            z.feed(c, v);
        }
        assert_eq!(z.advance(), Ok(Step::Left));
        for (step, axes) in moves {
            assert_eq!(z.step(), *step);
            for (c, v) in *axes {
                z.feed(c, *v);
            }
            z.advance().unwrap();
        }
        z
    }

    #[test]
    fn the_wizard_finds_the_wheel_and_both_pedals_from_what_moved() {
        let z = run_wizard(&[
            (Step::Left, &[("s", -0.9), ("noise", 0.32)]),
            (Step::Right, &[("s", 0.95)]),
            (Step::Throttle, &[("s", 0.0), ("t", -1.0)]),
            (Step::Brake, &[("t", 1.0), ("b", 0.8)]),
        ]);
        assert_eq!(z.step(), Step::Handbrake);
        let c = z.config();
        let s = c.steer.as_ref().unwrap();
        assert_eq!((s.code.as_str(), s.left, s.centre, s.right), ("s", -0.9, 0.0, 0.95));
        let t = c.throttle.as_ref().unwrap();
        assert_eq!((t.code.as_str(), t.released, t.pressed), ("t", 1.0, -1.0));
        let b = c.brake.as_ref().unwrap();
        assert_eq!((b.code.as_str(), b.released, b.pressed), ("b", -1.0, 0.8));
    }

    #[test]
    fn the_wizard_asks_again_when_nothing_moved_or_the_wheel_went_the_wrong_way() {
        let mut z = Wizard::new();
        assert!(z.advance().is_err(), "nothing has reported");
        for (c, v) in [("s", 0.0), ("t", 1.0)] {
            z.feed(c, v);
        }
        z.advance().unwrap();
        assert!(z.advance().is_err(), "the wheel did not move");
        z.feed("s", -0.8);
        z.advance().unwrap();
        z.feed("s", -0.8);
        assert!(z.advance().is_err(), "still turned left on the right step");
        assert_eq!(z.step(), Step::Right);
    }

    fn wizard_at_buttons() -> Wizard {
        run_wizard(&[
            (Step::Left, &[("s", -0.9)]),
            (Step::Right, &[("s", 0.9)]),
            (Step::Throttle, &[("s", 0.0), ("t", -1.0)]),
            (Step::Brake, &[("t", 1.0), ("b", 0.8)]),
            (Step::Handbrake, &[]),
            (Step::Clutch, &[]),
        ])
    }

    fn wizard_at_handbrake() -> Wizard {
        let mut z = Wizard::new();
        for (c, v) in [("s", 0.0), ("t", 1.0), ("b", -1.0), ("h", -1.0), ("c", 1.0)] {
            z.feed(c, v);
        }
        z.advance().unwrap();
        for (c, v) in [("s", -0.9), ("s", 0.9), ("t", -1.0), ("b", 0.8)] {
            z.feed(c, v);
            z.advance().unwrap();
        }
        assert_eq!(z.step(), Step::Handbrake);
        z
    }

    #[test]
    fn a_pulled_lever_becomes_an_analog_handbrake_even_if_it_also_clicks_a_button() {
        let mut z = wizard_at_handbrake();
        z.feed("h", 1.0);
        assert!(z.press("click").is_err(), "the moving lever wins over its button");
        z.advance().unwrap();
        assert!(z.config().buttons.is_empty());
        let mut w = Wheel::new(z.config().clone());
        w.feed("h", -1.0);
        assert!(!w.handbrake());
        w.feed("h", 1.0);
        assert!(w.handbrake());
    }

    #[test]
    fn a_lever_first_moved_at_its_own_step_is_learned_instead_of_skipped() {
        let mut z = run_wizard(&[
            (Step::Left, &[("s", -0.9)]),
            (Step::Right, &[("s", 0.9)]),
            (Step::Throttle, &[("s", 0.0), ("t", -1.0)]),
            (Step::Brake, &[("t", 1.0), ("b", 0.8)]),
        ]);
        for v in [-0.95, 0.0, 1.0] {
            z.feed("lever", v);
        }
        assert!(z.press("click").is_err(), "the moving lever wins over its button");
        z.advance().unwrap();
        let lever = z.config().handbrake.as_ref().unwrap();
        assert_eq!((lever.code.as_str(), lever.released, lever.pressed), ("lever", -0.95, 1.0));
    }

    #[test]
    fn a_wheel_that_was_not_at_rest_when_first_seen_is_not_given_a_wrong_centre() {
        let mut z = Wizard::new();
        z.feed("t", 1.0);
        z.advance().unwrap();
        for v in [-0.3, -0.9] {
            z.feed("s", v);
        }
        assert!(z.advance().is_err(), "-0.3 is not the centre");
        assert_eq!(z.step(), Step::Left);
    }

    #[test]
    fn a_pressed_button_becomes_the_handbrake_and_holds_it_while_down() {
        let mut z = wizard_at_handbrake();
        assert_eq!(z.press("hb"), Ok(Some(Step::Clutch)));
        let mut w = Wheel::new(z.config().clone());
        assert!(!w.handbrake());
        w.feed("hb", 1.0);
        assert!(w.handbrake());
        w.feed("hb", 0.0);
        assert!(!w.handbrake());
    }

    #[test]
    fn a_pedal_pressed_at_the_clutch_step_becomes_the_clutch_and_nothing_pressed_skips_it() {
        let mut z = wizard_at_handbrake();
        z.advance().unwrap();
        assert_eq!(z.step(), Step::Clutch);
        z.feed("c", -1.0);
        assert_eq!(z.advance(), Ok(Step::Button(WheelButton::ALL[0])));
        let c = z.config().clutch.as_ref().unwrap();
        assert_eq!((c.code.as_str(), c.released, c.pressed), ("c", 1.0, -1.0));
        let mut w = Wheel::new(z.config().clone());
        w.feed("c", 1.0);
        assert_eq!(w.clutch(), 0.0);
        w.feed("c", -1.0);
        assert_eq!(w.clutch(), 1.0);
    }

    #[test]
    fn nothing_pressed_at_the_clutch_step_skips_it() {
        let mut z = wizard_at_handbrake();
        z.advance().unwrap();
        z.advance().unwrap();
        assert!(z.config().clutch.is_none());
        assert_eq!(Wheel::new(z.config().clone()).clutch(), 0.0);
    }

    #[test]
    fn the_wizard_learns_each_button_from_the_press_and_finishes_after_the_last() {
        let mut z = wizard_at_buttons();
        for (i, b) in WheelButton::ALL.iter().enumerate() {
            assert_eq!(z.step(), Step::Button(*b));
            let code = format!("btn{i}");
            let next = z.press(&code).unwrap().unwrap();
            assert_eq!(next, WheelButton::ALL.get(i + 1).map_or(Step::Done, |&n| Step::Button(n)));
        }
        let w = Wheel::new(z.config().clone());
        for (i, b) in WheelButton::ALL.iter().enumerate() {
            assert_eq!(w.button_for(&format!("btn{i}"), true), Some(*b));
        }
        assert_eq!(w.button_for("other", true), None);
    }

    #[test]
    fn the_wheel_or_a_pedal_is_refused_as_a_button() {
        let mut z = wizard_at_buttons();
        let before = z.step();
        assert!(z.press("s").is_err(), "the steering axis is not a button");
        assert!(z.press("t").is_err(), "the throttle is not a button");
        assert_eq!(z.step(), before);
    }

    #[test]
    fn a_button_already_taken_is_refused_and_the_step_stays_and_enter_skips_a_button() {
        let mut z = wizard_at_buttons();
        z.press("x").unwrap();
        let before = z.step();
        let err = z.press("x").unwrap_err();
        assert!(err.contains("gear up"), "the refusal names the action the button already has: {err}");
        assert_eq!(z.step(), before);
        z.advance().unwrap();
        assert_ne!(z.step(), before, "skipping moves on");
        assert_eq!(z.config().buttons.len(), 1, "a skipped button gets no binding");
    }

    #[test]
    fn a_press_outside_a_button_step_changes_nothing() {
        let mut z = Wizard::new();
        assert_eq!(z.press("x"), Ok(None));
        assert!(z.config().buttons.is_empty());
    }

    #[test]
    fn a_button_held_when_the_wheel_is_turned_off_is_still_released() {
        let c = WheelConfig { buttons: vec![ButtonBind { button: WheelButton::Back, code: "b".into() }], ..WheelConfig::default() };
        let mut w = Wheel::new(c);
        assert_eq!(w.button_for("b", true), Some(WheelButton::Back));
        w.disabled = true;
        assert_eq!(w.button_for("b", false), Some(WheelButton::Back), "or the car keeps the handbrake on");
        assert_eq!(w.button_for("b", true), None);
    }

    #[test]
    fn a_disabled_wheel_gives_no_buttons_and_an_old_config_without_buttons_still_loads() {
        let c = WheelConfig { buttons: vec![ButtonBind { button: WheelButton::Accept, code: "a".into() }], ..WheelConfig::default() };
        let mut w = Wheel::new(c);
        assert_eq!(w.button_for("a", true), Some(WheelButton::Accept));
        w.disabled = true;
        assert_eq!(w.button_for("a", true), None);
        assert!(WheelConfig::from_json(r#"{"steer":null}"#).is_some_and(|c| c.buttons.is_empty()));
    }

    fn input(rack_nm: f64, live: bool, dt_s: f32) -> FeelIn {
        FeelIn { rack_nm, full_nm: 6.0, gain: 1.0, live, dt_s, centre_spring: 0.4, centre_fade_kmh: 30.0, damper: 0.2, smoothing_s: 0.0, ..Default::default() }
    }

    #[test]
    fn force_feedback_is_off_unless_driving_with_the_wheel() {
        let driving = || FfbGates { wheel_active: true, ..Default::default() };
        assert!(ffb_live(driving()));
        assert!(!ffb_live(FfbGates::default()), "no active wheel");
        for (name, g) in [
            ("menu", FfbGates { menu_up: true, ..driving() }),
            ("paused", FfbGates { paused: true, ..driving() }),
            ("replay", FfbGates { replaying: true, ..driving() }),
            ("spectating", FfbGates { spectating: true, ..driving() }),
            ("loading", FfbGates { loading: true, ..driving() }),
        ] {
            assert!(!ffb_live(g), "{name}");
        }
    }

    #[test]
    fn feel_pulls_the_wheel_against_the_rack_torque() {
        let mut f = Feel::default();
        assert!(f.step(input(3.0, true, 10.0)).force < 0.0);
        assert!(f.step(input(-3.0, true, 10.0)).force > 0.0);
    }

    #[test]
    fn feel_ramps_in_and_cuts_at_once() {
        let mut f = Feel::default();
        let first = f.step(input(-3.0, true, 0.1)).force.abs();
        let settled = f.step(input(-3.0, true, 10.0)).force.abs();
        assert!(first > 0.0 && first < settled, "the first step is a fraction of the settled force ({first} vs {settled})");
        assert_eq!(f.step(input(-3.0, false, 0.016)).force, 0.0);
    }

    #[test]
    fn feel_fades_out_after_the_finish_line_and_stays_out() {
        let mut f = Feel::default();
        let full = f.step(input(-3.0, true, 10.0)).force;
        let finishing = |f: &mut Feel, dt_s: f32| f.step(FeelIn { finishing: true, ..input(-3.0, true, dt_s) }).force;
        let half = finishing(&mut f, Feel::FADE_OUT_S / 2.0);
        assert!(half > 0.0 && half < full, "partway through it is weaker but not gone ({half} of {full})");
        assert_eq!(finishing(&mut f, Feel::FADE_OUT_S), 0.0);
        assert_eq!(finishing(&mut f, 10.0), 0.0);
        assert_eq!(f.step(FeelIn { finishing: true, ..input(-3.0, false, 0.016) }).force, 0.0);
    }

    #[test]
    fn feel_gives_every_strength_between_nothing_and_the_limit_and_never_passes_the_limit() {
        let mut f = Feel::default();
        let forces: Vec<f32> = [0.5, 1.0, 2.0, 4.0, 8.0, 100.0].iter().map(|&nm| f.step(input(-nm, true, 10.0)).force).collect();
        assert!(forces.windows(2).all(|w| w[1] > w[0]), "stronger torque is a stronger force, with no step up to the limit ({forces:?})");
        assert!(forces.iter().all(|&v| v > 0.0 && v <= 1.0));
        assert!(forces[2] < 0.99, "twice the reference torque is not yet the limit");
    }

    #[test]
    fn feel_smoothing_lags_a_sudden_torque_and_then_arrives() {
        let mut f = Feel::default();
        f.step(input(0.0, true, 10.0));
        let smoothed = FeelIn { smoothing_s: 0.1, ..input(-6.0, true, 0.016) };
        let first = f.step(smoothed).force;
        let mut last = first;
        for _ in 0..200 {
            last = f.step(smoothed).force;
        }
        assert!(first > 0.0 && first < 0.3 * last, "a step shows up gradually ({first} then {last})");
    }

    #[test]
    fn the_centring_spring_fades_with_speed_and_holds_when_the_game_is_paused() {
        let mut f = Feel::default();
        let at = |f: &mut Feel, kmh: f64, live: bool| f.step(FeelIn { speed_kmh: kmh, ..input(0.0, live, 0.016) });
        let (slow, medium, fast) = (at(&mut f, 0.0, true).spring, at(&mut f, 15.0, true).spring, at(&mut f, 60.0, true).spring);
        assert!(slow > medium && medium > fast && fast == 0.0);
        assert_eq!(at(&mut f, 0.0, false).spring, slow, "the wheel still centres in a menu");
        assert_eq!(at(&mut f, 0.0, false).force, 0.0);
    }

    #[test]
    fn the_scripted_drive_stays_in_range_and_covers_both_steering_sides_and_the_brake() {
        let samples: Vec<(f32, f32, f32)> = (0..(SCRIPT_SECONDS * 60.0) as usize).map(|i| script_drive(i as f64 / 60.0)).collect();
        assert!(samples.iter().all(|&(s, t, b)| s.abs() <= 1.0 && (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&b)));
        assert!(samples.iter().any(|s| s.0 > 0.5) && samples.iter().any(|s| s.0 < -0.5) && samples.iter().any(|s| s.2 > 0.5));
        let mut w = Wheel::new(script_config());
        let (s, t, b) = (0.5, 0.25, 0.75);
        w.feed(SCRIPT_STEER, s);
        w.feed(SCRIPT_THROTTLE, t * 2.0 - 1.0);
        w.feed(SCRIPT_BRAKE, b * 2.0 - 1.0);
        assert!(w.active());
        assert!((w.steer() - 0.5).abs() < 0.02 && (w.throttle() - t).abs() < 1e-5 && (w.brake() - b).abs() < 1e-5);
    }
}
