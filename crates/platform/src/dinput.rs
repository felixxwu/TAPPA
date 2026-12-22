//! Windows DirectInput for racing wheels: a report of every axis, button and hat by name, and a reader of the wheel's axes (the Windows gamepad layer hides most of a wheel).

use crate::pads::PadReport;

pub fn reports() -> Vec<PadReport> {
    #[cfg(windows)]
    {
        win::reports().unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

const MANY_BUTTONS: usize = 16;

pub const AXIS_RANGE: i32 = 65_535;
pub const CHANGE_MIN: f32 = 1.0 / 2048.0;
pub const READER_PAD: usize = 100;

pub fn axis_value(raw: u32, min: i32, max: i32) -> f32 {
    let span = (max - min).max(1) as f32;
    (((raw as i32).clamp(min, max) - min) as f32 / span) * 2.0 - 1.0
}

pub fn vendor_of(product_guid_data1: u32) -> u16 {
    (product_guid_data1 & 0xFFFF) as u16
}

pub fn axis_code(object_name: &str) -> String {
    format!("di:{object_name}")
}

pub const MAX_BUTTONS: usize = 128;
pub const HAT_DIRECTIONS: [&str; 4] = ["Up", "Right", "Down", "Left"];

pub fn button_code(index: usize) -> String {
    format!("di:Button {index}")
}

pub fn hat_code(hat: usize, direction: usize) -> String {
    format!("di:Hat{hat} {}", HAT_DIRECTIONS[direction])
}

pub fn hat_pressed(centideg: u32) -> [bool; 4] {
    if centideg & 0xFFFF == 0xFFFF {
        return [false; 4];
    }
    let deg = (centideg / 100) % 360;
    [deg >= 315 || deg <= 45, (45..=135).contains(&deg), (135..=225).contains(&deg), (225..=315).contains(&deg)]
}

pub fn control_codes(buttons: usize, hats: usize) -> Vec<String> {
    let mut codes: Vec<String> = (0..buttons).map(button_code).collect();
    codes.extend((0..hats).flat_map(|h| (0..HAT_DIRECTIONS.len()).map(move |d| hat_code(h, d))));
    codes
}

pub fn control_states(buttons: &[bool], hats: &[u32]) -> Vec<bool> {
    let mut states = buttons.to_vec();
    states.extend(hats.iter().flat_map(|&h| hat_pressed(h)));
    states
}

pub struct Sample {
    pub axes: Vec<f32>,
    pub buttons: Vec<bool>,
    pub hats: Vec<u32>,
}

pub struct Reader {
    #[cfg(windows)]
    dev: win::Reading,
    last: Vec<f32>,
    last_controls: Vec<bool>,
    #[cfg(windows)]
    retry_in: u32,
}

impl Default for Reader {
    fn default() -> Self {
        Reader { #[cfg(windows)] dev: win::Reading::none(), last: Vec::new(), last_controls: Vec::new(), #[cfg(windows)] retry_in: 0 }
    }
}

impl Reader {
    pub fn wheel_vendor(&self) -> Option<u16> {
        #[cfg(windows)]
        {
            self.dev.vendor()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn has_wheel(&self) -> bool {
        #[cfg(windows)]
        {
            self.dev.is_open()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn poll(&mut self, axes: &mut Vec<(String, f32)>, buttons: &mut Vec<(String, bool)>) {
        #[cfg(windows)]
        {
            if !self.dev.is_open() {
                if self.retry_in > 0 {
                    self.retry_in -= 1;
                    return;
                }
                self.retry_in = RETRY_FRAMES;
                self.dev = win::Reading::open();
                self.last.clear();
                self.last_controls.clear();
            }
            let Some(sample) = self.dev.read() else { return };
            let names = self.dev.axis_names().to_vec();
            self.emit(&sample, &names, axes, buttons);
        }
        #[cfg(not(windows))]
        let _ = (axes, buttons);
    }

    pub fn emit(&mut self, sample: &Sample, axis_names: &[String], axes: &mut Vec<(String, f32)>, buttons: &mut Vec<(String, bool)>) {
        self.last.resize(sample.axes.len(), f32::NAN);
        for ((name, &value), last) in axis_names.iter().zip(&sample.axes).zip(self.last.iter_mut()) {
            if last.is_nan() || (value - *last).abs() >= CHANGE_MIN {
                *last = value;
                axes.push((axis_code(name), value));
            }
        }
        let now = control_states(&sample.buttons, &sample.hats);
        let codes = control_codes(sample.buttons.len(), sample.hats.len());
        self.last_controls.resize(now.len(), false);
        for ((code, &state), last) in codes.into_iter().zip(&now).zip(self.last_controls.iter_mut()) {
            if state != *last {
                *last = state;
                buttons.push((code, state));
            }
        }
    }
}

#[cfg(windows)]
const RETRY_FRAMES: u32 = 180;

pub fn object_lines(axes: &[String], buttons: &[String], hats: &[String]) -> Vec<String> {
    let mut lines = vec![format!("Axes ({})", axes.len())];
    lines.extend(axes.iter().map(|n| format!("  {n}")));
    lines.push(format!("Buttons ({})", buttons.len()));
    match (buttons.len() > MANY_BUTTONS, buttons.first(), buttons.last()) {
        (true, Some(first), Some(last)) => lines.push(format!("  {first} .. {last}")),
        _ => lines.extend(buttons.iter().map(|n| format!("  {n}"))),
    }
    if !hats.is_empty() {
        lines.push(format!("Hats ({})", hats.len()));
        lines.extend(hats.iter().map(|n| format!("  {n}")));
    }
    lines
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows::core::{Interface, Result, GUID};
    use windows::Win32::Devices::HumanInterfaceDevice::*;
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

    #[derive(Default)]
    struct Objects {
        axes: Vec<String>,
        buttons: Vec<String>,
        hats: Vec<String>,
    }

    fn text(wide: &[u16]) -> String {
        let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        String::from_utf16_lossy(&wide[..len])
    }

    unsafe extern "system" fn collect_device(inst: *mut DIDEVICEINSTANCEW, out: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid instance, and `out` is the `Vec<(GUID, String)>` handed to `EnumDevices` below.
        let (inst, out) = unsafe { (&*inst, &mut *(out as *mut Vec<(GUID, String)>)) };
        out.push((inst.guidInstance, text(&inst.tszProductName)));
        BOOL(1)
    }

    unsafe extern "system" fn collect_object(obj: *mut DIDEVICEOBJECTINSTANCEW, out: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid object, and `out` is the `Objects` handed to `EnumObjects` below.
        let (obj, out) = unsafe { (&*obj, &mut *(out as *mut Objects)) };
        let label = format!("{} (offset {})", text(&obj.tszName), obj.dwOfs);
        if obj.dwType & DIDFT_AXIS != 0 {
            out.axes.push(label);
        } else if obj.dwType & DIDFT_BUTTON != 0 {
            out.buttons.push(label);
        } else if obj.dwType & DIDFT_POV != 0 {
            out.hats.push(label);
        }
        BOOL(1)
    }

    pub struct Reading(Option<Open>);

    struct Open {
        device: IDirectInputDevice8W,
        vendor: u16,
        names: Vec<String>,
        ranges: Vec<(i32, i32)>,
        raw: Vec<u32>,
        hats: usize,
        buttons: usize,
    }

    impl Reading {
        pub fn none() -> Reading {
            Reading(None)
        }

        pub fn is_open(&self) -> bool {
            self.0.is_some()
        }

        pub fn vendor(&self) -> Option<u16> {
            self.0.as_ref().map(|o| o.vendor)
        }

        pub fn open() -> Reading {
            Reading(open_reader().ok().flatten())
        }

        pub fn axis_names(&self) -> &[String] {
            self.0.as_ref().map_or(&[], |o| &o.names)
        }

        pub fn read(&mut self) -> Option<Sample> {
            let o = self.0.as_mut()?;
            // SAFETY: `raw` holds the data format's words (axes, hats, then button bytes) and its byte size is what is passed.
            let ok = unsafe {
                let _ = o.device.Poll();
                o.device.GetDeviceState((o.raw.len() * 4) as u32, o.raw.as_mut_ptr() as *mut c_void).is_ok()
            };
            if !ok {
                // SAFETY: plain call on a live interface; a lost device is re-acquired and read on the next frame.
                let acquired = unsafe { o.device.Acquire() };
                if acquired.is_err_and(|e| e.code().0 == DIERR_UNPLUGGED) {
                    self.0 = None;
                }
                return None;
            }
            let axes = o.names.len();
            let axis_values = o.raw[..axes].iter().zip(&o.ranges).map(|(&r, &(lo, hi))| axis_value(r, lo, hi)).collect();
            let hats = o.raw[axes..axes + o.hats].to_vec();
            // SAFETY: the words after the axes and hats are `buttons` bytes the device wrote, inside `raw`.
            let bytes = unsafe { std::slice::from_raw_parts(o.raw.as_ptr().add(axes + o.hats) as *const u8, o.buttons) };
            Some(Sample { axes: axis_values, buttons: bytes.iter().map(|b| b & 0x80 != 0).collect(), hats })
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: the interface is still valid here.
            let _ = unsafe { self.device.Unacquire() };
        }
    }

    #[derive(Default)]
    struct Controls {
        axes: Vec<(String, GUID, u32)>,
        hats: Vec<(GUID, u32)>,
        buttons: Vec<(GUID, u32)>,
    }

    unsafe extern "system" fn collect_controls(obj: *mut DIDEVICEOBJECTINSTANCEW, out: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid object, and `out` is the `Controls` handed to `EnumObjects` below.
        let (obj, out) = unsafe { (&*obj, &mut *(out as *mut Controls)) };
        if obj.dwType & DIDFT_AXIS != 0 {
            out.axes.push((text(&obj.tszName), obj.guidType, obj.dwType));
        } else if obj.dwType & DIDFT_POV != 0 {
            out.hats.push((obj.guidType, obj.dwType));
        } else if obj.dwType & DIDFT_BUTTON != 0 && out.buttons.len() < MAX_BUTTONS {
            out.buttons.push((obj.guidType, obj.dwType));
        }
        BOOL(1)
    }

    fn open_reader() -> Result<Option<Open>> {
        // SAFETY: plain DirectInput 8 calls; the format and its object list live until SetDataFormat returns.
        unsafe {
            let mut raw = std::ptr::null_mut();
            DirectInput8Create(GetModuleHandleW(None)?, DIRECTINPUT_VERSION, &IDirectInput8W::IID, &mut raw, None)?;
            let input = IDirectInput8W::from_raw(raw);
            let mut found: Vec<(GUID, String, u32)> = Vec::new();
            input.EnumDevices(DI8DEVCLASS_GAMECTRL, Some(collect_typed_device), &mut found as *mut _ as *mut c_void, DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK)?;
            let Some((guid, _, product)) = found.into_iter().next() else { return Ok(None) };
            let mut device = None;
            input.CreateDevice(&guid, &mut device, None)?;
            let Some(device): Option<IDirectInputDevice8W> = device else { return Ok(None) };
            let mut found_controls = Controls::default();
            device.EnumObjects(Some(collect_controls), &mut found_controls as *mut _ as *mut c_void, DIDFT_ALL)?;
            let Controls { axes, hats, buttons } = found_controls;
            if axes.is_empty() {
                return Ok(None);
            }
            let words = axes.len() + hats.len() + buttons.len().div_ceil(4);
            let mut objects: Vec<DIOBJECTDATAFORMAT> = Vec::new();
            for (i, (_, g, ty)) in axes.iter().enumerate() {
                objects.push(DIOBJECTDATAFORMAT { pguid: g, dwOfs: 4 * i as u32, dwType: *ty, dwFlags: 0 });
            }
            for (i, (g, ty)) in hats.iter().enumerate() {
                objects.push(DIOBJECTDATAFORMAT { pguid: g, dwOfs: 4 * (axes.len() + i) as u32, dwType: *ty, dwFlags: 0 });
            }
            for (i, (g, ty)) in buttons.iter().enumerate() {
                objects.push(DIOBJECTDATAFORMAT { pguid: g, dwOfs: (4 * (axes.len() + hats.len()) + i) as u32, dwType: *ty, dwFlags: 0 });
            }
            let mut format = DIDATAFORMAT { dwSize: std::mem::size_of::<DIDATAFORMAT>() as u32, dwObjSize: std::mem::size_of::<DIOBJECTDATAFORMAT>() as u32, dwFlags: DIDF_ABSAXIS, dwDataSize: 4 * words as u32, dwNumObjs: objects.len() as u32, rgodf: objects.as_mut_ptr() };
            device.SetCooperativeLevel(GetDesktopWindow(), DISCL_NONEXCLUSIVE | DISCL_BACKGROUND)?;
            device.SetDataFormat(&mut format)?;
            let ranges = axes
                .iter()
                .map(|(_, _, ty)| {
                    let mut range = DIPROPRANGE { diph: DIPROPHEADER { dwSize: std::mem::size_of::<DIPROPRANGE>() as u32, dwHeaderSize: std::mem::size_of::<DIPROPHEADER>() as u32, dwObj: *ty, dwHow: DIPH_BYID }, lMin: 0, lMax: AXIS_RANGE };
                    let _ = device.SetProperty(&DIPROP_RANGE, &mut range.diph);
                    match device.GetProperty(&DIPROP_RANGE, &mut range.diph) {
                        Ok(()) if range.lMax > range.lMin => (range.lMin, range.lMax),
                        _ => (0, AXIS_RANGE),
                    }
                })
                .collect();
            let _ = device.Acquire();
            Ok(Some(Open { device, vendor: vendor_of(product), names: axes.into_iter().map(|a| a.0).collect(), ranges, raw: vec![0; words], hats: hats.len(), buttons: buttons.len() }))
        }
    }

    unsafe extern "system" fn collect_typed_device(inst: *mut DIDEVICEINSTANCEW, out: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid instance, and `out` is the `Vec<(GUID, String, u32)>` handed to `EnumDevices` above.
        let (inst, out) = unsafe { (&*inst, &mut *(out as *mut Vec<(GUID, String, u32)>)) };
        out.push((inst.guidInstance, text(&inst.tszProductName), inst.guidProduct.data1));
        BOOL(1)
    }

    pub fn reports() -> Result<Vec<PadReport>> {
        // SAFETY: plain DirectInput 8 calls; every buffer handed over outlives the call that fills it.
        unsafe {
            let mut raw = std::ptr::null_mut();
            DirectInput8Create(GetModuleHandleW(None)?, DIRECTINPUT_VERSION, &IDirectInput8W::IID, &mut raw, None)?;
            let input = IDirectInput8W::from_raw(raw);
            let mut found: Vec<(GUID, String)> = Vec::new();
            input.EnumDevices(DI8DEVCLASS_GAMECTRL, Some(collect_device), &mut found as *mut _ as *mut c_void, DIEDFL_ATTACHEDONLY)?;
            let mut out = Vec::new();
            for (guid, name) in found {
                let mut device = None;
                input.CreateDevice(&guid, &mut device, None)?;
                let Some(device): Option<IDirectInputDevice8W> = device else { continue };
                let mut objects = Objects::default();
                device.EnumObjects(Some(collect_object), &mut objects as *mut _ as *mut c_void, DIDFT_ALL)?;
                out.push(PadReport { name, lines: object_lines(&objects.axes, &objects.buttons, &objects.hats) });
            }
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{axis_code, axis_value, control_codes, hat_pressed, object_lines, vendor_of, Reader, Sample, AXIS_RANGE};

    #[test]
    fn raw_axis_readings_map_the_axis_own_range_onto_minus_one_to_one() {
        for (lo, hi) in [(0, AXIS_RANGE), (-1000, 1000)] {
            assert_eq!(axis_value(lo as u32, lo, hi), -1.0);
            assert_eq!(axis_value(hi as u32, lo, hi), 1.0);
            assert!(axis_value(((lo + hi) / 2) as u32, lo, hi).abs() < 1e-3);
            assert_eq!(axis_value((hi + 5000) as u32, lo, hi), 1.0, "a reading past the range is clipped");
        }
        assert_eq!(axis_code("X Axis"), "di:X Axis");
    }

    #[test]
    fn the_vendor_is_the_low_half_of_the_product_guid() {
        assert_eq!(vendor_of(0x0005_346e), 0x346e);
    }

    #[test]
    fn the_object_list_counts_axes_buttons_and_hats_and_skips_an_empty_hat_section() {
        let lines = object_lines(&["X Axis".into()], &["Button 0".into(), "Button 1".into()], &[]);
        assert_eq!(lines, ["Axes (1)", "  X Axis", "Buttons (2)", "  Button 0", "  Button 1"]);
        let many: Vec<String> = (0..40).map(|i| format!("Button {i}")).collect();
        assert_eq!(object_lines(&[], &many, &[]), ["Axes (0)", "Buttons (40)", "  Button 0 .. Button 39"], "a long run of buttons is one line");
        assert!(object_lines(&[], &[], &["Hat".into()]).contains(&"Hats (1)".to_string()));
    }

    #[test]
    fn a_hat_reads_as_up_right_down_left_and_a_diagonal_presses_two() {
        assert_eq!(hat_pressed(0xFFFF_FFFF), [false; 4], "centred");
        assert_eq!(hat_pressed(0), [true, false, false, false]);
        assert_eq!(hat_pressed(9000), [false, true, false, false]);
        assert_eq!(hat_pressed(18000), [false, false, true, false]);
        assert_eq!(hat_pressed(27000), [false, false, false, true]);
        assert_eq!(hat_pressed(4500), [true, true, false, false]);
        assert_eq!(hat_pressed(31500), [true, false, false, true]);
    }

    #[test]
    fn every_button_and_hat_direction_has_its_own_code() {
        let codes = control_codes(3, 1);
        assert_eq!(codes.len(), 3 + 4);
        let mut unique = codes.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), codes.len());
    }

    #[test]
    fn the_reader_sends_a_button_only_when_it_changes() {
        let mut r = Reader::default();
        let (mut axes, mut buttons) = (Vec::new(), Vec::new());
        let names = vec!["X Axis".to_string()];
        let sample = |b0: bool, hat: u32| Sample { axes: vec![0.0], buttons: vec![b0, false], hats: vec![hat] };
        r.emit(&sample(false, 0xFFFF_FFFF), &names, &mut axes, &mut buttons);
        assert!(buttons.is_empty(), "nothing is pressed at the start");
        r.emit(&sample(true, 0xFFFF_FFFF), &names, &mut axes, &mut buttons);
        assert_eq!(buttons, [("di:Button 0".to_string(), true)]);
        buttons.clear();
        r.emit(&sample(true, 0xFFFF_FFFF), &names, &mut axes, &mut buttons);
        assert!(buttons.is_empty(), "a held button is not repeated");
        r.emit(&sample(false, 9000), &names, &mut axes, &mut buttons);
        assert_eq!(buttons, [("di:Button 0".to_string(), false), ("di:Hat0 Right".to_string(), true)]);
        assert_eq!(axes.len(), 1, "an axis is sent once when it first reads and not again while still");
    }
}
