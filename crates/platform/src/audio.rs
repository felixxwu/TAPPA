//! Audio output and `.ogg` decoding: the device callback that runs `synth::mix::Mixer` (cpal natively, AAudio on Android, an AudioWorklet on web; iOS is a stub for now), and the handle the game talks to it through.

use std::sync::Arc;
use synth::mix::{ring, Command, EngineFrame, Mixer, Sender, Slot, Track};

/// The main thread's end of the audio thread: commands go in a ring, the engine frame replaces the slot's value.
pub struct AudioHandle {
    commands: Sender<Command>,
    slot: Arc<Slot>,
    pub rate: f64,
}

impl AudioHandle {
    /// A full ring drops the command rather than wait; the ring holds far more than a frame produces.
    pub fn send(&mut self, c: Command) -> bool {
        self.commands.push(c).is_ok()
    }

    pub fn publish(&self, frame: &EngineFrame) {
        self.slot.write(frame);
    }
}

/// Keeps the device stream alive; dropping it stops the sound.
pub struct AudioOut {
    _stream: Box<dyn std::any::Any>,
}

/// Mixer and handle for a given sample rate, with no device behind them (tests, headless).
pub fn detached(rate: f64) -> (AudioHandle, Mixer) {
    let (tx, rx) = ring();
    let slot = Arc::new(Slot::new());
    (AudioHandle { commands: tx, slot: slot.clone(), rate }, Mixer::new(rate, rx, slot))
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let device = cpal::default_host().default_output_device().ok_or("no audio output device")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!("unsupported sample format {:?}", config.sample_format()));
    }
    let channels = config.channels() as usize;
    let (handle, mut mixer) = detached(config.sample_rate().0 as f64);
    let mut block = [[0.0f32; 2]; 1024];
    let stream = device
        .build_output_stream(
            &config.into(),
            move |data: &mut [f32], _| {
                for out in data.chunks_mut(block.len() * channels) {
                    let n = out.len() / channels;
                    mixer.render(&mut block[..n]);
                    for (frame, s) in out.chunks_mut(channels).zip(&block) {
                        for (c, v) in frame.iter_mut().enumerate() {
                            *v = if channels == 1 { (s[0] + s[1]) * 0.5 } else if c < 2 { s[c] } else { 0.0 };
                        }
                    }
                }
            },
            |e| eprintln!("audio stream error: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((AudioOut { _stream: Box::new(stream) }, handle))
}

/// A worker thread runs the mixer into a ring in the shared wasm memory, and an AudioWorklet plays the ring; needs the page's `initThreadPool`.
#[cfg(target_arch = "wasm32")]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    const FRAMES: usize = 4096;
    const BLOCK: usize = 128;
    // How far the mixer renders ahead of the speaker: the delay on every sound, and the slack before a busy worker crackles.
    const AHEAD: u32 = 2048;
    let ring: &'static mut [[f32; 2]] = Box::leak(vec![[0.0f32; 2]; FRAMES].into_boxed_slice());
    let cursors: &'static [AtomicU32; 2] = Box::leak(Box::new([AtomicU32::new(0), AtomicU32::new(0)]));
    let rate = web::start_audio(wasm_bindgen::memory(), ring.as_ptr() as u32, cursors.as_ptr() as u32, FRAMES as u32);
    let (handle, mut mixer) = detached(rate);
    rayon::spawn(move || {
        let mut block = [[0.0f32; 2]; BLOCK];
        loop {
            let (read, write) = (cursors[0].load(Ordering::Acquire), cursors[1].load(Ordering::Relaxed));
            if write.wrapping_sub(read) + BLOCK as u32 > AHEAD {
                // Keeps draining commands while the browser holds the sound back (no click yet), so the ring never fills up.
                crate::worker_load::timed(|| mixer.render(&mut []));
                std::thread::sleep(std::time::Duration::from_millis(2));
                continue;
            }
            crate::worker_load::timed(|| mixer.render(&mut block));
            for (i, f) in block.iter().enumerate() {
                ring[(write as usize + i) % FRAMES] = *f;
            }
            cursors[1].store(write.wrapping_add(BLOCK as u32), Ordering::Release);
        }
    });
    Ok((AudioOut { _stream: Box::new(()) }, handle))
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
const PROCESSOR = `registerProcessor('ring-player', class extends AudioWorkletProcessor {
  constructor(o) {
    super();
    const { memory, ring, cursors, frames } = o.processorOptions;
    this.ring = new Float32Array(memory, ring, frames * 2);
    this.cursors = new Uint32Array(memory, cursors, 2);
    this.frames = frames;
  }
  process(_, outputs) {
    const [l, r] = outputs[0];
    const read = Atomics.load(this.cursors, 0);
    const have = Math.min((Atomics.load(this.cursors, 1) - read) >>> 0, l.length);
    for (let i = 0; i < have; i++) {
      const j = ((read + i) % this.frames) * 2;
      l[i] = this.ring[j];
      r[i] = this.ring[j + 1];
    }
    Atomics.store(this.cursors, 0, (read + have) >>> 0);
    return true;
  }
});`;

export function start_audio(memory, ring, cursors, frames) {
  const ctx = new AudioContext({ latencyHint: 'interactive' });
  window.__audio = ctx;
  const resume = () => { if (ctx.state !== 'running') ctx.resume(); };
  for (const e of ['keydown', 'pointerdown', 'touchend']) addEventListener(e, resume, { capture: true });
  const url = URL.createObjectURL(new Blob([PROCESSOR], { type: 'text/javascript' }));
  ctx.audioWorklet.addModule(url).then(() => {
    const node = new AudioWorkletNode(ctx, 'ring-player', { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { memory: memory.buffer, ring, cursors, frames } });
    node.connect(ctx.destination);
  }).catch((e) => console.error('audio worklet failed: ' + e));
  return ctx.sampleRate;
}
"#)]
    extern "C" {
        pub fn start_audio(memory: JsValue, ring: u32, cursors: u32, frames: u32) -> f64;
    }
}

/// AAudio plays a float stereo stream at 48 kHz (the system resamples if the device runs at another rate).
#[cfg(target_os = "android")]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioPerformanceMode, AudioStreamBuilder};
    const RATE: i32 = 48_000;
    let (handle, mut mixer) = detached(RATE as f64);
    let stream = AudioStreamBuilder::new()
        .and_then(|b| {
            b.direction(AudioDirection::Output)
                .format(AudioFormat::PCM_Float)
                .channel_count(2)
                .sample_rate(RATE)
                .performance_mode(AudioPerformanceMode::LowLatency)
                .data_callback(Box::new(move |_, data, frames| {
                    // SAFETY: AAudio hands over `frames` interleaved stereo f32 frames to fill.
                    let out = unsafe { std::slice::from_raw_parts_mut(data as *mut [f32; 2], frames as usize) };
                    mixer.render(out);
                    AudioCallbackResult::Continue
                }))
                .error_callback(Box::new(|_, e| eprintln!("audio stream error: {e:?}")))
                .open_stream()
        })
        .map_err(|e| format!("{e:?}"))?;
    stream.request_start().map_err(|e| format!("{e:?}"))?;
    Ok((AudioOut { _stream: Box::new(stream) }, handle))
}

#[cfg(target_os = "ios")]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    Err("audio output is not built for this platform yet".into())
}

/// Decodes a Vorbis file to stereo at `rate`, for a worker thread (`Workers::spawn`) at load time.
pub fn decode_ogg(bytes: &[u8], rate: f64) -> Result<Track, String> {
    use lewton::inside_ogg::OggStreamReader;
    let mut r = OggStreamReader::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (src_rate, channels) = (r.ident_hdr.audio_sample_rate as f64, r.ident_hdr.audio_channels as usize);
    let mut frames: Vec<[f32; 2]> = Vec::new();
    while let Some(packet) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
        for f in packet.chunks_exact(channels) {
            let l = f[0] as f32 / 32768.0;
            frames.push([l, if channels > 1 { f[1] as f32 / 32768.0 } else { l }]);
        }
    }
    Ok(Track { frames: resample(&frames, src_rate, rate) })
}

fn resample(frames: &[[f32; 2]], from: f64, to: f64) -> Vec<[f32; 2]> {
    if frames.is_empty() || from == to {
        return frames.to_vec();
    }
    let n = (frames.len() as f64 * to / from) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * from / to;
            let (a, t) = (p as usize, (p - p.floor()) as f32);
            let (x, y) = (frames[a.min(frames.len() - 1)], frames[(a + 1).min(frames.len() - 1)]);
            [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use synth::mix::Bus;

    #[test]
    fn the_handle_reaches_the_mixer() {
        let (mut h, mut m) = detached(22050.0);
        h.send(Command::Beep { hz: 880.0, sec: 0.05, amp: 1.0, decay: 0.0 });
        let mut out = vec![[0.0; 2]; 512];
        m.render(&mut out);
        assert!(out.iter().any(|f| f[0].abs() > 0.1));
        h.send(Command::BusMute { bus: Bus::Master, mute: true });
        h.send(Command::Beep { hz: 880.0, sec: 0.05, amp: 1.0, decay: 0.0 });
        m.render(&mut out);
        assert!(out.iter().all(|f| f[0] == 0.0));
    }

    #[test]
    fn resampling_changes_the_length_by_the_rate_ratio() {
        let frames = vec![[0.5, -0.5]; 1000];
        assert_eq!(resample(&frames, 44100.0, 22050.0).len(), 500);
        assert_eq!(resample(&frames, 22050.0, 22050.0).len(), 1000);
        assert!(resample(&frames, 44100.0, 48000.0).iter().all(|f| (f[0] - 0.5).abs() < 1e-6));
    }

    #[test]
    fn a_real_music_file_decodes_to_stereo_at_the_asked_rate() {
        let Ok(bytes) = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../music/skillz1.ogg")) else { return };
        let t = decode_ogg(&bytes, 22050.0).unwrap();
        assert!(t.frames.len() > 22050);
        assert!(t.frames.iter().any(|f| f[0] != 0.0));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(decode_ogg(b"not an ogg file", 22050.0).is_err());
    }
}
