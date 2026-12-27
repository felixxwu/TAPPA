//! Reads a DualShock 4 on a Mac over Bluetooth in its full report mode, where the gamepad layer lists it but hears nothing from it.

use crate::input::{DeviceEvent, PadAxis, PadButton};

const FULL_REPORT: u8 = 0x11;
const STICK_REST: f32 = 0.1;

const BUTTONS: [(PadButton, usize, u8); 11] = [
    (PadButton::West, 7, 0x10),
    (PadButton::South, 7, 0x20),
    (PadButton::East, 7, 0x40),
    (PadButton::North, 7, 0x80),
    (PadButton::LeftShoulder, 8, 0x01),
    (PadButton::RightShoulder, 8, 0x02),
    (PadButton::Select, 8, 0x10),
    (PadButton::Start, 8, 0x20),
    (PadButton::LeftStick, 8, 0x40),
    (PadButton::RightStick, 8, 0x80),
    (PadButton::Mode, 9, 0x01),
];

fn stick(raw: u8) -> f32 {
    let value = f32::from(raw) / 127.5 - 1.0;
    if value.abs() < STICK_REST { 0.0 } else { value }
}

fn d_pad(direction: u8) -> [(PadButton, bool); 4] {
    [
        (PadButton::DPadUp, matches!(direction, 7 | 0 | 1)),
        (PadButton::DPadRight, matches!(direction, 1..=3)),
        (PadButton::DPadDown, matches!(direction, 3..=5)),
        (PadButton::DPadLeft, matches!(direction, 5..=7)),
    ]
}

pub struct Controls {
    buttons: [(PadButton, bool); 15],
    axes: [(PadAxis, f32); 6],
}

impl Controls {
    pub fn read(report: &[u8]) -> Option<Controls> {
        if report.len() < 12 || report[0] != FULL_REPORT {
            return None;
        }
        let d_pad = d_pad(report[7] & 0x0f);
        let buttons = std::array::from_fn(|i| match BUTTONS.get(i) {
            Some(&(button, byte, bit)) => (button, report[byte] & bit != 0),
            None => d_pad[i - BUTTONS.len()],
        });
        let axes = [
            (PadAxis::LeftX, stick(report[3])),
            (PadAxis::LeftY, -stick(report[4])),
            (PadAxis::RightX, stick(report[5])),
            (PadAxis::RightY, -stick(report[6])),
            (PadAxis::LeftTrigger, f32::from(report[10]) / 255.0),
            (PadAxis::RightTrigger, f32::from(report[11]) / 255.0),
        ];
        Some(Controls { buttons, axes })
    }
}

#[derive(Default)]
pub struct Pad(Option<Controls>);

impl Pad {
    pub fn hear(&mut self, report: &[u8], pad: usize, out: &mut Vec<DeviceEvent>) {
        let Some(now) = Controls::read(report) else { return };
        let before = self.0.as_ref();
        for (i, &(button, pressed)) in now.buttons.iter().enumerate() {
            if pressed != before.is_some_and(|b| b.buttons[i].1) {
                out.push(DeviceEvent::PadButton { pad, button, pressed });
            }
        }
        for (i, &(axis, value)) in now.axes.iter().enumerate() {
            if value != before.map_or(0.0, |b| b.axes[i].1) {
                out.push(DeviceEvent::PadAxis { pad, axis, value });
            }
        }
        self.0 = Some(now);
    }
}

#[cfg(target_os = "macos")]
pub use mac::Reader;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use objc2_core_foundation::{CFArray, CFDictionary, CFIndex, CFNumber, CFRetained, CFRunLoop, CFString};
    use objc2_io_kit::{kIOHIDProductIDKey, kIOHIDVendorIDKey, IOHIDDevice, IOHIDManager, IOHIDReportType, IOReturn};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::ptr::NonNull;

    const VENDOR: u16 = 0x054c;
    const PRODUCTS: [u16; 2] = [0x05c4, 0x09cc];

    fn is_dualshock(vendor: Option<u16>, product: Option<u16>) -> bool {
        vendor == Some(VENDOR) && product.is_some_and(|p| PRODUCTS.contains(&p))
    }

    enum Heard {
        Report(usize, Vec<u8>),
        Gone(usize),
    }

    type Inbox = RefCell<Vec<Heard>>;

    unsafe extern "C-unwind" fn on_report(inbox: *mut c_void, _: IOReturn, device: *mut c_void, _: IOHIDReportType, _: u32, report: NonNull<u8>, len: CFIndex) {
        // SAFETY: `inbox` is the `Inbox` the `Reader` keeps alive, and the system passes `len` readable bytes.
        let (inbox, report) = unsafe { (&*(inbox as *const Inbox), std::slice::from_raw_parts(report.as_ptr(), len.max(0) as usize)) };
        inbox.borrow_mut().push(Heard::Report(device as usize, report.to_vec()));
    }

    unsafe extern "C-unwind" fn on_removal(inbox: *mut c_void, _: IOReturn, _: *mut c_void, device: NonNull<IOHIDDevice>) {
        // SAFETY: `inbox` is the `Inbox` the `Reader` keeps alive.
        let inbox = unsafe { &*(inbox as *const Inbox) };
        inbox.borrow_mut().push(Heard::Gone(device.as_ptr() as usize));
    }

    pub struct Reader {
        manager: CFRetained<IOHIDManager>,
        run_loop: CFRetained<CFRunLoop>,
        mode: CFRetained<CFString>,
        inbox: Box<Inbox>,
        pads: Vec<(usize, Pad)>,
    }

    impl Reader {
        pub fn open() -> Option<Reader> {
            let key = |k: &std::ffi::CStr| CFString::from_str(&k.to_string_lossy());
            let (vendor, product) = (key(kIOHIDVendorIDKey), key(kIOHIDProductIDKey));
            let matchers = PRODUCTS.map(|p| CFDictionary::from_slices(&[&*vendor, &*product], &[&*CFNumber::new_i32(VENDOR.into()), &*CFNumber::new_i32(p.into())]));
            let reader = Reader { manager: IOHIDManager::new(None, 0), run_loop: CFRunLoop::current()?, mode: CFString::from_static_str("tappa.dualshock"), inbox: Box::default(), pads: Vec::new() };
            let inbox = &*reader.inbox as *const Inbox as *mut c_void;
            // SAFETY: the matchers are dictionaries of numbers, and `inbox` is boxed and outlives the schedule that `Drop` removes.
            unsafe {
                reader.manager.set_device_matching_multiple(Some(CFArray::from_retained_objects(&matchers).as_opaque()));
                reader.manager.register_input_report_callback(Some(on_report), inbox);
                reader.manager.register_device_removal_callback(Some(on_removal), inbox);
                reader.manager.schedule_with_run_loop(&reader.run_loop, &reader.mode);
            }
            reader.manager.open(0);
            Some(reader)
        }

        pub fn poll(&mut self, gilrs: &gilrs::Gilrs, out: &mut Vec<DeviceEvent>) {
            let ids: Vec<usize> = gilrs.gamepads().filter(|(_, p)| is_dualshock(p.vendor_id(), p.product_id())).map(|(id, _)| id.into()).collect();
            CFRunLoop::run_in_mode(Some(&self.mode), 0.0, false);
            for heard in self.inbox.take() {
                match heard {
                    Heard::Gone(device) => self.pads.retain(|(d, _)| *d != device),
                    Heard::Report(device, report) => {
                        let nth = self.pads.iter().position(|(d, _)| *d == device).unwrap_or_else(|| {
                            self.pads.push((device, Pad::default()));
                            self.pads.len() - 1
                        });
                        if let Some(&id) = ids.get(nth) {
                            self.pads[nth].1.hear(&report, id, out);
                        }
                    }
                }
            }
        }
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            // SAFETY: the same run loop and mode `open` scheduled the manager on.
            unsafe { self.manager.unschedule_from_run_loop(&self.run_loop, &self.mode) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_rest() -> [u8; 78] {
        let mut r = [0; 78];
        r[..12].copy_from_slice(&[0x11, 0xc0, 0, 0x7f, 0x7f, 0x7f, 0x7f, 0x08, 0, 0xa8, 0, 0]);
        r
    }

    fn heard(pad: &mut Pad, change: impl Fn(&mut [u8; 78])) -> Vec<DeviceEvent> {
        let mut report = at_rest();
        change(&mut report);
        let mut out = Vec::new();
        pad.hear(&report, 3, &mut out);
        out
    }

    fn button(button: PadButton, pressed: bool) -> DeviceEvent {
        DeviceEvent::PadButton { pad: 3, button, pressed }
    }

    fn axis(axis: PadAxis, value: f32) -> DeviceEvent {
        DeviceEvent::PadAxis { pad: 3, axis, value }
    }

    #[test]
    fn a_pad_at_rest_says_nothing_even_with_worn_sticks_and_a_running_counter() {
        let mut pad = Pad::default();
        assert_eq!(heard(&mut pad, |_| {}), []);
        assert_eq!(heard(&mut pad, |r| (r[3], r[9]) = (0x78, 0xb0)), []);
    }

    #[test]
    fn a_button_is_sent_once_when_pressed_and_once_when_let_go() {
        let mut pad = Pad::default();
        assert_eq!(heard(&mut pad, |r| r[7] = 0x28), [button(PadButton::South, true)]);
        assert_eq!(heard(&mut pad, |r| r[7] = 0x28), []);
        assert_eq!(heard(&mut pad, |_| {}), [button(PadButton::South, false)]);
        assert_eq!(heard(&mut pad, |r| r[8] = 0x20), [button(PadButton::Start, true)]);
    }

    #[test]
    fn a_diagonal_on_the_d_pad_holds_both_directions() {
        let mut pad = Pad::default();
        assert_eq!(heard(&mut pad, |r| r[7] = 1), [button(PadButton::DPadUp, true), button(PadButton::DPadRight, true)]);
        assert_eq!(heard(&mut pad, |r| r[7] = 7), [button(PadButton::DPadRight, false), button(PadButton::DPadLeft, true)]);
    }

    #[test]
    fn sticks_point_up_and_right_as_positive_and_triggers_run_from_zero_to_one() {
        let mut pad = Pad::default();
        assert_eq!(heard(&mut pad, |r| (r[3], r[4]) = (255, 0)), [axis(PadAxis::LeftX, 1.0), axis(PadAxis::LeftY, 1.0)]);
        assert_eq!(heard(&mut pad, |_| {}), [axis(PadAxis::LeftX, 0.0), axis(PadAxis::LeftY, 0.0)]);
        assert_eq!(heard(&mut pad, |r| r[11] = 255), [axis(PadAxis::RightTrigger, 1.0)]);
        assert_eq!(heard(&mut pad, |r| r[11] = 51), [axis(PadAxis::RightTrigger, 0.2)]);
    }

    #[test]
    fn simple_or_cut_short_reports_are_left_to_the_gamepad_layer() {
        let mut pad = Pad::default();
        assert_eq!(heard(&mut pad, |r| (r[0], r[7]) = (0x01, 0x28)), []);
        let mut out = Vec::new();
        pad.hear(&at_rest()[..8], 3, &mut out);
        assert_eq!(out, []);
    }
}
