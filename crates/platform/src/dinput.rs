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

pub struct Reader {
    #[cfg(windows)]
    dev: win::Reading,
    last: Vec<f32>,
    retry_in: u32,
}

impl Default for Reader {
    fn default() -> Self {
        Reader { #[cfg(windows)] dev: win::Reading::none(), last: Vec::new(), retry_in: 0 }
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

    pub fn poll(&mut self, out: &mut Vec<(String, f32)>) {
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
            }
            let Some((names, values)) = self.dev.read() else { return };
            self.last.resize(values.len(), f32::NAN);
            for ((name, value), last) in names.iter().zip(values).zip(self.last.iter_mut()) {
                if last.is_nan() || (value - *last).abs() >= CHANGE_MIN {
                    *last = value;
                    out.push((axis_code(name), value));
                }
            }
        }
        #[cfg(not(windows))]
        let _ = out;
    }
}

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

        pub fn read(&mut self) -> Option<(&[String], Vec<f32>)> {
            let o = self.0.as_mut()?;
            // SAFETY: `raw` holds one u32 per axis in the data format, and its byte size is what is passed.
            let ok = unsafe {
                let _ = o.device.Poll();
                o.device.GetDeviceState((o.raw.len() * 4) as u32, o.raw.as_mut_ptr() as *mut c_void).is_ok()
            };
            if !ok {
                // SAFETY: plain call on a live interface; a lost device is re-acquired and read on the next frame.
                let _ = unsafe { o.device.Acquire() };
                return None;
            }
            Some((&o.names, o.raw.iter().zip(&o.ranges).map(|(&r, &(lo, hi))| axis_value(r, lo, hi)).collect()))
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: the interface is still valid here.
            let _ = unsafe { self.device.Unacquire() };
        }
    }

    unsafe extern "system" fn collect_axis(obj: *mut DIDEVICEOBJECTINSTANCEW, out: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid object, and `out` is the `Vec<(String, GUID, u32)>` handed to `EnumObjects` below.
        let (obj, out) = unsafe { (&*obj, &mut *(out as *mut Vec<(String, GUID, u32)>)) };
        if obj.dwType & DIDFT_AXIS != 0 {
            out.push((text(&obj.tszName), obj.guidType, obj.dwType));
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
            let mut axes: Vec<(String, GUID, u32)> = Vec::new();
            device.EnumObjects(Some(collect_axis), &mut axes as *mut _ as *mut c_void, DIDFT_ALL)?;
            if axes.is_empty() {
                return Ok(None);
            }
            let mut objects: Vec<DIOBJECTDATAFORMAT> = axes.iter().enumerate().map(|(i, (_, g, ty))| DIOBJECTDATAFORMAT { pguid: g, dwOfs: 4 * i as u32, dwType: *ty, dwFlags: 0 }).collect();
            let mut format = DIDATAFORMAT { dwSize: std::mem::size_of::<DIDATAFORMAT>() as u32, dwObjSize: std::mem::size_of::<DIOBJECTDATAFORMAT>() as u32, dwFlags: DIDF_ABSAXIS, dwDataSize: 4 * axes.len() as u32, dwNumObjs: axes.len() as u32, rgodf: objects.as_mut_ptr() };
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
            Ok(Some(Open { device, vendor: vendor_of(product), names: axes.into_iter().map(|a| a.0).collect(), ranges, raw: vec![0; objects.len()] }))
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
    use super::{axis_code, axis_value, object_lines, vendor_of, AXIS_RANGE};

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
}
