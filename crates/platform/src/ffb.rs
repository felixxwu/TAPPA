//! Force feedback for a racing wheel: a constant force, a centring spring and a damper on the first force-feedback device (Windows DirectInput only), written from its own 500 Hz thread with a road rumble mixed in.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use winit::window::Window;

pub const LOOP_HZ: f64 = 500.0;

#[derive(Default)]
struct Shared {
    force: AtomicU32,
    spring: AtomicU32,
    damper: AtomicU32,
    rumble_amp: AtomicU32,
    rumble_hz: AtomicU32,
    stop: AtomicBool,
}

fn put(slot: &AtomicU32, v: f32) {
    slot.store(v.to_bits(), Ordering::Relaxed);
}

#[cfg(windows)]
fn get(slot: &AtomicU32) -> f32 {
    f32::from_bits(slot.load(Ordering::Relaxed))
}

pub const WOBBLE_STRENGTH_HZ: f32 = 7.0;
pub const WOBBLE_TIMING_HZ: f32 = 4.0;
pub const WOBBLE_TIMING_RAD: f32 = 0.9;

fn gradient(i: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

pub fn perlin(x: f32) -> f32 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let (a, b) = (gradient(i as i32) * f, gradient(i as i32 + 1) * (f - 1.0));
    ((a + (b - a) * u) * 2.0).clamp(-1.0, 1.0)
}

pub fn rumble_wave(phase: f32, seconds: f32) -> f32 {
    let strength = 0.65 + 0.35 * perlin(seconds * WOBBLE_STRENGTH_HZ);
    let timing = WOBBLE_TIMING_RAD * perlin(seconds * WOBBLE_TIMING_HZ + 100.0);
    strength * (std::f32::consts::TAU * phase + timing).sin()
}

pub struct Ffb {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub name: String,
}

impl Ffb {
    pub fn open(window: &Window) -> Result<Ffb, String> {
        #[cfg(windows)]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let handle = window.window_handle().map_err(|e| e.to_string())?.as_raw();
            let RawWindowHandle::Win32(h) = handle else { return Err("no window handle".into()) };
            let hwnd = h.hwnd.get();
            let shared = Arc::new(Shared::default());
            let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
            let worker = shared.clone();
            let thread = std::thread::Builder::new().name("ffb".into()).spawn(move || run(hwnd, worker, tx)).map_err(|e| e.to_string())?;
            match rx.recv() {
                Ok(Ok(name)) => Ok(Ffb { shared, thread: Some(thread), name }),
                Ok(Err(e)) => {
                    let _ = thread.join();
                    Err(e)
                }
                Err(e) => Err(e.to_string()),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            Err("force feedback needs Windows".into())
        }
    }

    pub fn set(&mut self, force: f32, spring: f32, damper: f32) {
        put(&self.shared.force, force);
        put(&self.shared.spring, spring);
        put(&self.shared.damper, damper);
    }

    pub fn set_rumble(&mut self, amplitude: f32, hz: f32) {
        put(&self.shared.rumble_amp, amplitude.clamp(0.0, 1.0));
        put(&self.shared.rumble_hz, hz.clamp(0.0, LOOP_HZ as f32 / 4.0));
    }
}

impl Drop for Ffb {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(windows)]
fn run(hwnd: isize, shared: Arc<Shared>, tx: std::sync::mpsc::Sender<Result<String, String>>) {
    use std::time::{Duration, Instant};
    let mut dev = match win::open(hwnd) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("force feedback: {e}");
            let _ = tx.send(Err(e.to_string()));
            return;
        }
    };
    let _ = tx.send(Ok(dev.name.clone()));
    let period = Duration::from_secs_f64(1.0 / LOOP_HZ);
    let (mut phase, mut seconds, mut last) = (0.0f64, 0.0f64, Instant::now());
    while !shared.stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        let dt = (started - last).as_secs_f64().min(0.05);
        last = started;
        seconds += dt;
        phase = (phase + get(&shared.rumble_hz) as f64 * dt).fract();
        let force = get(&shared.force) + get(&shared.rumble_amp) * rumble_wave(phase as f32, seconds as f32);
        dev.set(force.clamp(-1.0, 1.0), get(&shared.spring), get(&shared.damper));
        if let Some(rest) = period.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

pub fn magnitude(force: f32) -> i32 {
    (force.clamp(-1.0, 1.0) * 10_000.0).round() as i32
}

#[cfg(windows)]
mod win {
    use super::magnitude;
    use std::ffi::c_void;
    use windows::core::{Error, Interface, Result, GUID, HRESULT};
    use windows::Win32::Devices::HumanInterfaceDevice::*;
    use windows::Win32::Foundation::{BOOL, HWND};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    const INFINITE: u32 = u32::MAX;

    pub struct Device {
        device: IDirectInputDevice8W,
        constant: Slot,
        spring: Slot,
        damper: Slot,
        pub name: String,
    }

    struct Slot {
        effect: IDirectInputEffect,
        condition: bool,
        last: i32,
    }

    unsafe extern "system" fn first_device(inst: *mut DIDEVICEINSTANCEW, out: *mut c_void) -> BOOL {
        // SAFETY: DirectInput passes a valid instance, and `out` is the `Option<(GUID, String)>` handed to `EnumDevices` below.
        let (inst, out) = unsafe { (&*inst, &mut *(out as *mut Option<(GUID, String)>)) };
        let len = inst.tszProductName.iter().position(|&c| c == 0).unwrap_or(inst.tszProductName.len());
        *out = Some((inst.guidInstance, String::from_utf16_lossy(&inst.tszProductName[..len])));
        BOOL(0)
    }

    fn effect_with(params: *mut c_void, size: usize, axes: &mut [u32; 1], direction: &mut [i32; 1]) -> DIEFFECT {
        DIEFFECT {
            dwSize: std::mem::size_of::<DIEFFECT>() as u32,
            dwFlags: DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS,
            dwDuration: INFINITE,
            dwSamplePeriod: 0,
            dwGain: 10_000,
            dwTriggerButton: DIEB_NOTRIGGER,
            dwTriggerRepeatInterval: 0,
            cAxes: 1,
            rgdwAxes: axes.as_mut_ptr(),
            rglDirection: direction.as_mut_ptr(),
            lpEnvelope: std::ptr::null_mut(),
            cbTypeSpecificParams: size as u32,
            lpvTypeSpecificParams: params,
            dwStartDelay: 0,
        }
    }

    fn condition(strength: i32) -> DICONDITION {
        DICONDITION { lOffset: 0, lPositiveCoefficient: strength, lNegativeCoefficient: strength, dwPositiveSaturation: 10_000, dwNegativeSaturation: 10_000, lDeadBand: 0 }
    }

    fn params_of(constant: &mut DICONSTANTFORCE, cond: &mut DICONDITION, is_condition: bool) -> (*mut c_void, usize) {
        if is_condition {
            (cond as *mut DICONDITION as *mut c_void, std::mem::size_of::<DICONDITION>())
        } else {
            (constant as *mut DICONSTANTFORCE as *mut c_void, std::mem::size_of::<DICONSTANTFORCE>())
        }
    }

    fn create(device: &IDirectInputDevice8W, kind: &GUID, is_condition: bool) -> Result<Slot> {
        let (mut constant, mut cond, mut axes, mut direction) = (DICONSTANTFORCE { lMagnitude: 0 }, condition(0), [0u32], [0i32]);
        let (params, size) = params_of(&mut constant, &mut cond, is_condition);
        let mut desc = effect_with(params, size, &mut axes, &mut direction);
        let mut effect = None;
        // SAFETY: `desc` and the parameters it points at outlive the call; the device is acquired.
        unsafe { device.CreateEffect(kind, &mut desc, &mut effect, None)? };
        let effect: IDirectInputEffect = effect.ok_or_else(|| Error::from_hresult(HRESULT(-1)))?;
        // SAFETY: the effect was just created on this device.
        unsafe { effect.Start(1, 0)? };
        Ok(Slot { effect, condition: is_condition, last: 0 })
    }

    pub fn open(hwnd: isize) -> Result<Device> {
        // SAFETY: plain DirectInput 8 calls on interfaces and buffers that live for the whole call; the data format struct is only read during the call that receives it.
        unsafe {
            let mut raw = std::ptr::null_mut();
            DirectInput8Create(GetModuleHandleW(None)?, DIRECTINPUT_VERSION, &IDirectInput8W::IID, &mut raw, None)?;
            let input = IDirectInput8W::from_raw(raw);
            let mut found: Option<(GUID, String)> = None;
            input.EnumDevices(DI8DEVCLASS_GAMECTRL, Some(first_device), &mut found as *mut _ as *mut c_void, DIEDFL_ATTACHEDONLY | DIEDFL_FORCEFEEDBACK)?;
            let (guid, name) = found.ok_or_else(|| Error::new(HRESULT(-1), "no force-feedback device attached"))?;
            let mut device = None;
            input.CreateDevice(&guid, &mut device, None)?;
            let device: IDirectInputDevice8W = device.ok_or_else(|| Error::from_hresult(HRESULT(-1)))?;

            let mut objects = [DIOBJECTDATAFORMAT { pguid: &GUID_XAxis, dwOfs: 0, dwType: DIDFT_AXIS | DIDFT_ANYINSTANCE | DIDFT_FFACTUATOR, dwFlags: 0 }];
            let mut format = DIDATAFORMAT { dwSize: std::mem::size_of::<DIDATAFORMAT>() as u32, dwObjSize: std::mem::size_of::<DIOBJECTDATAFORMAT>() as u32, dwFlags: DIDF_ABSAXIS, dwDataSize: 4, dwNumObjs: 1, rgodf: objects.as_mut_ptr() };
            device.SetCooperativeLevel(HWND(hwnd), DISCL_EXCLUSIVE | DISCL_FOREGROUND)?;
            device.SetDataFormat(&mut format)?;
            let mut centring = DIPROPDWORD { diph: DIPROPHEADER { dwSize: std::mem::size_of::<DIPROPDWORD>() as u32, dwHeaderSize: std::mem::size_of::<DIPROPHEADER>() as u32, dwObj: 0, dwHow: DIPH_DEVICE }, dwData: DIPROPAUTOCENTER_OFF };
            let _ = device.SetProperty(&DIPROP_AUTOCENTER, &mut centring.diph);
            device.Acquire()?;

            let constant = create(&device, &GUID_ConstantForce, false)?;
            let spring = create(&device, &GUID_Spring, true)?;
            let damper = create(&device, &GUID_Damper, true)?;
            Ok(Device { device, constant, spring, damper, name })
        }
    }

    impl Slot {
        fn update(&mut self, device: &IDirectInputDevice8W, magnitude: i32) {
            if magnitude == self.last {
                return;
            }
            let (mut constant, mut cond, mut axes, mut direction) = (DICONSTANTFORCE { lMagnitude: magnitude }, condition(magnitude), [0u32], [0i32]);
            let (params, size) = params_of(&mut constant, &mut cond, self.condition);
            let mut desc = effect_with(params, size, &mut axes, &mut direction);
            // SAFETY: `desc` and what it points at outlive both calls.
            let ok = unsafe {
                self.effect.SetParameters(&mut desc, DIEP_TYPESPECIFICPARAMS).is_ok() || {
                    let _ = device.Acquire();
                    self.effect.SetParameters(&mut desc, DIEP_TYPESPECIFICPARAMS | DIEP_START).is_ok()
                }
            };
            if ok {
                self.last = magnitude;
            }
        }
    }

    impl Device {
        pub fn set(&mut self, force: f32, spring: f32, damper: f32) {
            self.constant.update(&self.device, magnitude(force));
            self.spring.update(&self.device, magnitude(spring.clamp(0.0, 1.0)));
            self.damper.update(&self.device, magnitude(damper.clamp(0.0, 1.0)));
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: all interfaces are still valid here.
            unsafe {
                for slot in [&self.constant, &self.spring, &self.damper] {
                    let _ = slot.effect.Stop();
                }
                let _ = self.device.Unacquire();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{magnitude, perlin, rumble_wave};

    #[test]
    fn the_rumble_wave_stays_within_one_and_is_not_a_repeating_tone() {
        let (mut cycle_a, mut cycle_b) = (vec![], vec![]);
        for n in 0..100 {
            let phase = n as f32 / 100.0;
            cycle_a.push(rumble_wave(phase, 0.3));
            cycle_b.push(rumble_wave(phase, 1.7));
        }
        assert!(cycle_a.iter().chain(&cycle_b).all(|v| v.abs() <= 1.0));
        let apart: f32 = cycle_a.iter().zip(&cycle_b).map(|(a, b)| (a - b).abs()).sum();
        assert!(apart > 1.0, "two cycles differ, so it reads as rough ground and not a pure tone");
    }

    #[test]
    fn perlin_noise_is_smooth_bounded_and_zero_on_the_grid() {
        assert_eq!(perlin(3.0), 0.0);
        let mut last = perlin(0.0);
        for n in 1..2000 {
            let v = perlin(n as f32 * 0.01);
            assert!(v.abs() <= 1.0 && (v - last).abs() < 0.1, "no jumps: {last} -> {v}");
            last = v;
        }
    }

    #[test]
    fn force_maps_to_directinput_range_and_never_exceeds_it() {
        assert_eq!(magnitude(0.0), 0);
        assert_eq!(magnitude(1.0), 10_000);
        assert_eq!(magnitude(-1.0), -10_000);
        assert_eq!(magnitude(5.0), 10_000);
        assert_eq!(magnitude(-5.0), -10_000);
    }
}
