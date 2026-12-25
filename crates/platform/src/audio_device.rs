//! The native sound device: plays the mixer through the system's default output, and moves it to the new default when that device goes away.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use synth::mix::Mixer;

const RETRY_MS: f64 = 1000.0;
const MOST_SKIPPED_MS: f64 = 100.0;
const SOURCE_FRAMES: usize = 128;

type SharedMixer = Arc<Mutex<Mixer>>;
type Stream = Box<dyn Any>;

pub struct AudioOut {
    stream: Option<Stream>,
    mixer: SharedMixer,
    lost: Arc<AtomicBool>,
    last_ms: f64,
    retry_at_ms: f64,
}

impl AudioOut {
    pub fn open(mixer_at: impl FnOnce(f64) -> Mixer) -> Result<AudioOut, String> {
        let device = Device::default_output()?;
        let mut out = AudioOut::silent(mixer_at(device.rate()));
        out.stream = Some(device.play(out.mixer.clone(), out.lost.clone())?);
        Ok(out)
    }

    fn silent(mixer: Mixer) -> AudioOut {
        AudioOut { stream: None, mixer: Arc::new(Mutex::new(mixer)), lost: Arc::default(), last_ms: 0.0, retry_at_ms: 0.0 }
    }

    pub fn follow_default_device(&mut self, now_ms: f64) {
        self.replace_lost_stream(now_ms, |mixer, lost| Device::default_output()?.play(mixer, lost));
    }

    fn replace_lost_stream(&mut self, now_ms: f64, start: impl FnOnce(SharedMixer, Arc<AtomicBool>) -> Result<Stream, String>) {
        let since_last_ms = (now_ms - self.last_ms).clamp(0.0, MOST_SKIPPED_MS);
        self.last_ms = now_ms;
        if !self.lost.load(Ordering::Acquire) {
            return;
        }
        let just_lost = self.stream.take().is_some();
        if now_ms >= self.retry_at_ms {
            self.retry_at_ms = now_ms + RETRY_MS;
            self.lost.store(false, Ordering::Release);
            match start(self.mixer.clone(), self.lost.clone()) {
                Ok(stream) => {
                    self.stream = Some(stream);
                    return;
                }
                Err(e) => {
                    self.lost.store(true, Ordering::Release);
                    if just_lost {
                        eprintln!("no audio device to move to yet: {e}");
                    }
                }
            }
        }
        self.play_unheard(since_last_ms);
    }

    fn play_unheard(&self, ms: f64) {
        if let Ok(mut mixer) = self.mixer.try_lock() {
            let frames = (ms / 1000.0 * mixer.rate()) as usize;
            mixer.render(&mut vec![[0.0; 2]; frames]);
        }
    }
}

struct Feed {
    mixer: SharedMixer,
    step: f64,
    at: f64,
    between: [[f32; 2]; 2],
    source: [[f32; 2]; SOURCE_FRAMES],
    used: usize,
}

impl Feed {
    fn new(mixer: SharedMixer, device_rate: f64) -> Feed {
        let step = mixer.lock().map_or(1.0, |m| m.rate() / device_rate);
        Feed { mixer, step, at: 0.0, between: [[0.0; 2]; 2], source: [[0.0; 2]; SOURCE_FRAMES], used: SOURCE_FRAMES }
    }

    fn fill(&mut self, out: &mut [[f32; 2]]) {
        let Ok(mut mixer) = self.mixer.try_lock() else {
            out.fill([0.0; 2]);
            return;
        };
        if self.step == 1.0 {
            mixer.render(out);
            return;
        }
        for frame in out {
            self.at += self.step;
            while self.at >= 1.0 {
                if self.used == SOURCE_FRAMES {
                    mixer.render(&mut self.source);
                    self.used = 0;
                }
                self.between = [self.between[1], self.source[self.used]];
                self.used += 1;
                self.at -= 1.0;
            }
            let [a, b] = self.between;
            *frame = std::array::from_fn(|c| a[c] + (b[c] - a[c]) * self.at as f32);
        }
    }
}

#[cfg(not(target_os = "android"))]
fn to_channels([left, right]: [f32; 2], frame: &mut [f32]) {
    match frame {
        [only] => *only = (left + right) * 0.5,
        [l, r, others @ ..] => {
            (*l, *r) = (left, right);
            others.fill(0.0);
        }
        [] => {}
    }
}

#[cfg(not(target_os = "android"))]
struct Device {
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
}

#[cfg(not(target_os = "android"))]
impl Device {
    fn default_output() -> Result<Device, String> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let device = cpal::default_host().default_output_device().ok_or("no audio output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        if config.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("unsupported sample format {:?}", config.sample_format()));
        }
        Ok(Device { device, config })
    }

    fn rate(&self) -> f64 {
        self.config.sample_rate().0 as f64
    }

    fn play(self, mixer: SharedMixer, lost: Arc<AtomicBool>) -> Result<Stream, String> {
        let mut feed = Feed::new(mixer, self.rate());
        use cpal::traits::{DeviceTrait, StreamTrait};
        let channels = self.config.channels() as usize;
        let mut block = [[0.0f32; 2]; 1024];
        let stream = self
            .device
            .build_output_stream(
                &self.config.into(),
                move |data: &mut [f32], _| {
                    for out in data.chunks_mut(block.len() * channels) {
                        let n = out.len() / channels;
                        feed.fill(&mut block[..n]);
                        for (frame, s) in out.chunks_mut(channels).zip(&block) {
                            to_channels(*s, frame);
                        }
                    }
                },
                move |e| {
                    eprintln!("audio stream error: {e}");
                    lost.store(true, Ordering::Release);
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Box::new(stream))
    }
}

#[cfg(target_os = "android")]
struct Device;

#[cfg(target_os = "android")]
impl Device {
    const RATE: i32 = 48_000;

    fn default_output() -> Result<Device, String> {
        Ok(Device)
    }

    fn rate(&self) -> f64 {
        Self::RATE as f64
    }

    fn play(self, mixer: SharedMixer, lost: Arc<AtomicBool>) -> Result<Stream, String> {
        let mut feed = Feed::new(mixer, self.rate());
        use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioPerformanceMode, AudioStreamBuilder};
        let stream = AudioStreamBuilder::new()
            .and_then(|b| {
                b.direction(AudioDirection::Output)
                    .format(AudioFormat::PCM_Float)
                    .channel_count(2)
                    .sample_rate(Self::RATE)
                    .performance_mode(AudioPerformanceMode::LowLatency)
                    .data_callback(Box::new(move |_, data, frames| {
                        // SAFETY: AAudio hands over `frames` interleaved stereo f32 frames to fill.
                        let out = unsafe { std::slice::from_raw_parts_mut(data as *mut [f32; 2], frames as usize) };
                        feed.fill(out);
                        AudioCallbackResult::Continue
                    }))
                    .error_callback(Box::new(move |_, e| {
                        eprintln!("audio stream error: {e:?}");
                        lost.store(true, Ordering::Release);
                    }))
                    .open_stream()
            })
            .map_err(|e| format!("{e:?}"))?;
        stream.request_start().map_err(|e| format!("{e:?}"))?;
        Ok(Box::new(stream))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::detached;
    use synth::mix::Command;

    fn beep(sec: f32) -> Command {
        Command::Beep { hz: 500.0, sec, amp: 0.5, decay: 0.0 }
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn a_mono_device_hears_both_sides_and_a_surround_one_only_the_front_pair() {
        let (mut mono, mut stereo, mut surround) = ([9.0], [9.0; 2], [9.0; 6]);
        to_channels([0.2, 0.6], &mut mono);
        to_channels([0.2, 0.6], &mut stereo);
        to_channels([0.2, 0.6], &mut surround);
        assert_eq!(mono, [0.4]);
        assert_eq!(stereo, [0.2, 0.6]);
        assert_eq!(surround, [0.2, 0.6, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_lost_device_is_replaced_once_and_the_mixer_plays_on_there() {
        let (mut handle, mixer) = detached(48000.0);
        let mut out = AudioOut::silent(mixer);
        out.stream = Some(Box::new(()));
        out.replace_lost_stream(0.0, |_, _| panic!("nothing is lost yet"));
        handle.send(beep(1.0));
        out.lost.store(true, Ordering::Release);
        let mut moved = None;
        out.replace_lost_stream(16.0, |mixer, _| {
            moved = Some(Feed::new(mixer, 48000.0));
            Ok(Box::new(()))
        });
        let mut heard = [[0.0; 2]; 480];
        moved.unwrap().fill(&mut heard);
        assert!(heard.iter().any(|f| f[0].abs() > 0.1));
        out.replace_lost_stream(32.0, |_, _| panic!("the new device is fine"));
    }

    #[test]
    fn with_no_device_left_it_tries_once_a_second_while_the_sound_runs_on_unheard() {
        let (mut handle, mixer) = detached(48000.0);
        let mut out = AudioOut::silent(mixer);
        out.stream = Some(Box::new(()));
        out.lost.store(true, Ordering::Release);
        let mut tries = 0;
        for frame in 0..150 {
            assert!(handle.send(beep(0.05)) && handle.send(beep(0.05)), "commands pile up");
            out.replace_lost_stream(frame as f64 * 20.0, |_, _| {
                tries += 1;
                Err("none".into())
            });
        }
        assert_eq!(tries, 3);
        for frame in 150..160 {
            out.replace_lost_stream(frame as f64 * 20.0, |_, _| Err("none".into()));
        }
        let mut late = [[1.0; 2]; 480];
        out.mixer.lock().unwrap().render(&mut late);
        assert!(late.iter().all(|f| f[0] == 0.0), "old beeps wait for the next device");
    }

    #[test]
    fn a_device_that_opens_but_fails_at_once_is_not_reopened_every_frame() {
        let (_handle, mixer) = detached(48000.0);
        let mut out = AudioOut::silent(mixer);
        out.stream = Some(Box::new(()));
        out.lost.store(true, Ordering::Release);
        let mut opened = 0;
        for frame in 0..150 {
            out.replace_lost_stream(frame as f64 * 20.0, |_, lost| {
                opened += 1;
                lost.store(true, Ordering::Release);
                Ok(Box::new(()))
            });
        }
        assert_eq!(opened, 3);
    }

    #[test]
    fn a_device_at_another_rate_plays_the_same_pitch() {
        for device_rate in [44100.0, 48000.0, 96000.0] {
            let (mut handle, mixer) = detached(48000.0);
            handle.send(beep(2.0));
            let mut second = vec![[0.0; 2]; device_rate as usize];
            Feed::new(Arc::new(Mutex::new(mixer)), device_rate).fill(&mut second);
            let cycles = second.windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count();
            assert!((498..=501).contains(&cycles), "{device_rate}: {cycles}");
            let jump = second.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.05, "{device_rate}: a click of {jump}");
        }
    }
}
