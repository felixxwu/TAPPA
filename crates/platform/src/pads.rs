//! A console look at each connected controller: its name, ids, force-feedback support, and every raw axis and button it reports.

use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub struct PadInfo {
    pub id: usize,
    pub name: String,
    pub os_name: String,
    pub vendor: Option<u16>,
    pub product: Option<u16>,
    pub uuid: String,
    pub mapping: &'static str,
    pub force_feedback: bool,
    pub power: String,
}

pub fn describe(p: &PadInfo) -> String {
    let id = |v: Option<u16>| v.map_or("?".to_string(), |v| format!("{v:04x}"));
    let mut s = String::new();
    let _ = writeln!(s, "pad {}: {}", p.id, p.name);
    let _ = writeln!(s, "  system name   : {}", p.os_name);
    let _ = writeln!(s, "  vendor:product: {}:{}", id(p.vendor), id(p.product));
    let _ = writeln!(s, "  uuid          : {}", p.uuid);
    let _ = writeln!(s, "  mapping       : {}", p.mapping);
    let _ = writeln!(s, "  force feedback: {}", if p.force_feedback { "gilrs can send effects (rumble kinds only)" } else { "not available through gilrs" });
    let _ = write!(s, "  power         : {}", p.power);
    s
}

#[derive(Clone, Debug, PartialEq)]
pub struct PadReport {
    pub name: String,
    pub lines: Vec<String>,
}

pub fn input_lines(axes: &[(String, String)], buttons: &[(String, String)]) -> Vec<String> {
    let mut lines = vec![format!("Axes ({})", axes.len())];
    lines.extend(axes.iter().map(|(code, name)| format!("  axis {code}: {name}")));
    lines.push(format!("Buttons ({})", buttons.len()));
    lines.extend(buttons.iter().map(|(code, name)| format!("  button {code}: {name}")));
    lines
}

#[derive(Default)]
pub struct AxisRanges(BTreeMap<(usize, String), (f32, f32)>);

impl AxisRanges {
    pub fn note(&mut self, pad: usize, code: &str, value: f32) -> Option<(f32, f32)> {
        match self.0.get_mut(&(pad, code.to_string())) {
            None => {
                self.0.insert((pad, code.to_string()), (value, value));
                Some((value, value))
            }
            Some(r) if value < r.0 || value > r.1 => {
                *r = (r.0.min(value), r.1.max(value));
                Some(*r)
            }
            Some(_) => None,
        }
    }

    pub fn summary(&self) -> String {
        let mut s = String::new();
        for ((pad, code), (lo, hi)) in &self.0 {
            let _ = writeln!(s, "  pad {pad} axis {code}: {lo:+.3} .. {hi:+.3}");
        }
        s
    }
}

pub fn format_axis(pad: usize, name: &str, code: &str, value: f32, range: Option<(f32, f32)>) -> String {
    match range {
        Some((lo, hi)) => format!("pad {pad} axis {code} ({name}) {value:+.3}   seen {lo:+.3} .. {hi:+.3}"),
        None => format!("pad {pad} axis {code} ({name}) {value:+.3}"),
    }
}

pub fn format_button(pad: usize, name: &str, code: &str, pressed: bool) -> String {
    format!("pad {pad} button {code} ({name}) {}", if pressed { "pressed" } else { "released" })
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use gilrs::{EventType, Gamepad, Gilrs, MappingSource};
    use std::time::{Duration, Instant};

    pub fn info_of(id: usize, g: &Gamepad) -> PadInfo {
        PadInfo {
            id,
            name: g.name().to_string(),
            os_name: g.os_name().to_string(),
            vendor: g.vendor_id(),
            product: g.product_id(),
            uuid: g.uuid().iter().map(|b| format!("{b:02x}")).collect(),
            mapping: match g.mapping_source() {
                MappingSource::SdlMappings => "sdl mapping",
                MappingSource::Driver => "driver layout",
                MappingSource::None => "none (raw codes only)",
            },
            force_feedback: g.is_ff_supported(),
            power: format!("{:?}", g.power_info()),
        }
    }

    pub fn reports() -> Vec<PadReport> {
        let Ok(mut gilrs) = Gilrs::new() else { return vec![] };
        while gilrs.next_event_blocking(Some(Duration::from_millis(250))).is_some() {}
        gilrs
            .gamepads()
            .map(|(id, g)| {
                let info = info_of(usize::from(id), &g);
                let named_axis = |code: gilrs::ev::Code| ALL_AXES.iter().find(|a| g.axis_code(**a) == Some(code)).map_or("Unmapped".to_string(), |a| format!("{a:?}"));
                let named_button = |code: gilrs::ev::Code| ALL_BUTTONS.iter().find(|b| g.button_code(**b) == Some(code)).map_or("Unmapped".to_string(), |b| format!("{b:?}"));
                let axes: Vec<_> = g.state().axes().map(|(c, _)| (c.to_string(), named_axis(c))).collect();
                let buttons: Vec<_> = g.state().buttons().map(|(c, _)| (c.to_string(), named_button(c))).collect();
                let mut lines: Vec<String> = describe(&info).lines().skip(1).map(|l| l.trim().to_string()).collect();
                lines.extend(input_lines(&axes, &buttons));
                PadReport { name: info.name, lines }
            })
            .collect()
    }

    const ALL_AXES: [gilrs::Axis; 8] = [gilrs::Axis::LeftStickX, gilrs::Axis::LeftStickY, gilrs::Axis::LeftZ, gilrs::Axis::RightStickX, gilrs::Axis::RightStickY, gilrs::Axis::RightZ, gilrs::Axis::DPadX, gilrs::Axis::DPadY];
    const ALL_BUTTONS: [gilrs::Button; 19] = [
        gilrs::Button::South,
        gilrs::Button::East,
        gilrs::Button::North,
        gilrs::Button::West,
        gilrs::Button::C,
        gilrs::Button::Z,
        gilrs::Button::LeftTrigger,
        gilrs::Button::LeftTrigger2,
        gilrs::Button::RightTrigger,
        gilrs::Button::RightTrigger2,
        gilrs::Button::Select,
        gilrs::Button::Start,
        gilrs::Button::Mode,
        gilrs::Button::LeftThumb,
        gilrs::Button::RightThumb,
        gilrs::Button::DPadUp,
        gilrs::Button::DPadDown,
        gilrs::Button::DPadLeft,
        gilrs::Button::DPadRight,
    ];

    pub fn monitor(seconds: Option<f32>) -> Result<(), String> {
        let mut gilrs = Gilrs::new().map_err(|e| format!("could not start the controller backend: {e}"))?;
        let found: Vec<PadInfo> = gilrs.gamepads().map(|(id, g)| info_of(usize::from(id), &g)).collect();
        if found.is_empty() {
            println!("No controllers found yet. Plug one in; it is listed here when it appears.");
        }
        for p in &found {
            println!("{}\n", describe(p));
        }
        println!("Turn the wheel, press each pedal and button. Axis lines show the range seen so far. Ctrl+C to stop.\n");
        let end = seconds.map(|s| Instant::now() + Duration::from_secs_f32(s));
        let mut ranges = AxisRanges::default();
        let mut last_shown: BTreeMap<(usize, String), f32> = BTreeMap::new();
        #[cfg(target_os = "macos")]
        let mut dualshock = crate::dualshock::Reader::open();
        while end.is_none_or(|e| Instant::now() < e) {
            #[cfg(target_os = "macos")]
            if let Some(dualshock) = &mut dualshock {
                let mut heard = Vec::new();
                dualshock.poll(&gilrs, &mut heard);
                heard.iter().for_each(|ev| println!("full report: {ev:?}"));
            }
            let Some(ev) = gilrs.next_event_blocking(Some(Duration::from_millis(100))) else { continue };
            let pad = usize::from(ev.id);
            match ev.event {
                EventType::Connected => println!("{}\n", describe(&info_of(pad, &gilrs.gamepad(ev.id)))),
                EventType::Disconnected => println!("pad {pad} disconnected"),
                EventType::AxisChanged(axis, v, code) => {
                    let code = code.to_string();
                    let widened = ranges.note(pad, &code, v);
                    let shown = last_shown.get(&(pad, code.clone())).copied();
                    if widened.is_some() || shown.is_none_or(|s| (s - v).abs() >= 0.05) {
                        last_shown.insert((pad, code.clone()), v);
                        println!("{}", format_axis(pad, &format!("{axis:?}"), &code, v, widened));
                    }
                }
                EventType::ButtonPressed(b, code) => println!("{}", format_button(pad, &format!("{b:?}"), &code.to_string(), true)),
                EventType::ButtonReleased(b, code) => println!("{}", format_button(pad, &format!("{b:?}"), &code.to_string(), false)),
                _ => {}
            }
        }
        println!("\nAxis ranges seen:\n{}", ranges.summary());
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{info_of, monitor, reports};

#[cfg(target_arch = "wasm32")]
pub fn reports() -> Vec<PadReport> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad() -> PadInfo {
        PadInfo {
            id: 0,
            name: "Wheel base".into(),
            os_name: "Wheel base (USB)".into(),
            vendor: Some(0x346e),
            product: Some(0x0005),
            uuid: "00ff".into(),
            mapping: "none (raw codes only)",
            force_feedback: false,
            power: "Unknown".into(),
        }
    }

    #[test]
    fn a_description_names_the_device_its_ids_and_force_feedback() {
        let d = describe(&pad());
        assert!(d.contains("Wheel base"));
        assert!(d.contains("346e:0005"));
        assert!(d.contains("not available through gilrs"));
        let mut ff = pad();
        ff.force_feedback = true;
        assert!(describe(&ff).contains("gilrs can send effects"));
    }

    #[test]
    fn missing_ids_print_as_unknown() {
        let mut p = pad();
        p.vendor = None;
        assert!(describe(&p).contains("?:0005"));
    }

    #[test]
    fn ranges_report_only_when_they_widen_and_keep_each_axis_separate() {
        let mut r = AxisRanges::default();
        assert_eq!(r.note(0, "a", 0.0), Some((0.0, 0.0)), "the first reading counts");
        assert_eq!(r.note(0, "a", 0.0), None);
        assert_eq!(r.note(0, "a", 0.5), Some((0.0, 0.5)));
        assert_eq!(r.note(0, "a", 0.2), None, "inside the range");
        assert_eq!(r.note(0, "a", -1.0), Some((-1.0, 0.5)));
        assert_eq!(r.note(0, "b", 0.3), Some((0.3, 0.3)), "another code has its own range");
        assert_eq!(r.note(1, "a", 0.3), Some((0.3, 0.3)), "another pad too");
        let s = r.summary();
        assert!(s.contains("pad 0 axis a: -1.000 .. +0.500"));
        assert!(s.contains("pad 1 axis a"));
    }

    #[test]
    fn event_lines_carry_the_pad_the_code_and_the_value() {
        assert_eq!(format_axis(1, "Unknown", "0:3", -0.25, None), "pad 1 axis 0:3 (Unknown) -0.250");
        assert!(format_axis(1, "Unknown", "0:3", 1.0, Some((-1.0, 1.0))).ends_with("seen -1.000 .. +1.000"));
        assert_eq!(format_button(0, "South", "1:304", true), "pad 0 button 1:304 (South) pressed");
        assert!(format_button(0, "South", "1:304", false).ends_with("released"));
    }

    #[test]
    fn the_input_list_counts_and_names_every_axis_and_button() {
        let lines = input_lines(&[("0:48".into(), "LeftStickX".into()), ("0:49".into(), "Unmapped".into())], &[("1:304".into(), "South".into())]);
        assert_eq!(lines, ["Axes (2)", "  axis 0:48: LeftStickX", "  axis 0:49: Unmapped", "Buttons (1)", "  button 1:304: South"]);
        assert_eq!(input_lines(&[], &[]), ["Axes (0)", "Buttons (0)"]);
    }
}
