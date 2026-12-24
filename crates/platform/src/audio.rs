//! Audio output and `.ogg` decoding: what runs `synth::mix::Mixer` (`audio_device` natively and on Android, an AudioWorklet on web; iOS is a stub for now), and the handle the game talks to it through.

use synth::mix::{ring, slot, Command, EngineFrame, Mixer, Sender, SlotWriter, Track, ENGINES};

pub struct AudioHandle {
    commands: Sender<Command>,
    slot: SlotWriter,
    pub rate: f64,
}

impl AudioHandle {
    pub fn send(&mut self, c: Command) -> bool {
        self.commands.push(c).is_ok()
    }

    pub fn publish(&mut self, frames: &[EngineFrame; ENGINES]) {
        self.slot.write(frames);
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub use crate::audio_device::AudioOut;

#[cfg(any(target_arch = "wasm32", target_os = "ios"))]
pub struct AudioOut;

#[cfg(any(target_arch = "wasm32", target_os = "ios"))]
impl AudioOut {
    pub fn follow_default_device(&mut self, _now_ms: f64) {}
}

pub fn detached(rate: f64) -> (AudioHandle, Mixer) {
    let (tx, rx) = ring();
    let (writer, reader) = slot();
    (AudioHandle { commands: tx, slot: writer, rate }, Mixer::new(rate, rx, reader))
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    let mut handle = None;
    let out = AudioOut::open(|rate| {
        let (h, mixer) = detached(rate);
        handle = Some(h);
        mixer
    })?;
    Ok((out, handle.ok_or("the mixer was never made")?))
}

#[cfg(target_arch = "wasm32")]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    const FRAMES: usize = 4096;
    const BLOCK: usize = 128;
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
    Ok((AudioOut, handle))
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

#[cfg(target_os = "ios")]
pub fn open() -> Result<(AudioOut, AudioHandle), String> {
    Err("audio output is not built for this platform yet".into())
}

pub fn decode_ogg(bytes: &[u8], rate: f64) -> Result<Track, String> {
    use lewton::inside_ogg::OggStreamReader;
    let mut r = OggStreamReader::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (src_rate, channels) = (r.ident_hdr.audio_sample_rate as f64, r.ident_hdr.audio_channels as usize);
    let mut frames: Vec<[i16; 2]> = Vec::new();
    while let Some(packet) = r.read_dec_packet_itl().map_err(|e| e.to_string())? {
        for f in packet.chunks_exact(channels) {
            frames.push([f[0], if channels > 1 { f[1] } else { f[0] }]);
        }
    }
    Ok(Track { frames: resample(frames, src_rate, rate) })
}

fn resample(mut frames: Vec<[i16; 2]>, from: f64, to: f64) -> Vec<[i16; 2]> {
    if frames.is_empty() || from == to {
        frames.shrink_to_fit();
        return frames;
    }
    let n = (frames.len() as f64 * to / from) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * from / to;
            let (a, t) = (p as usize, (p - p.floor()) as f32);
            let (x, y) = (frames[a.min(frames.len() - 1)], frames[(a + 1).min(frames.len() - 1)]);
            std::array::from_fn(|c| (x[c] as f32 + (y[c] as f32 - x[c] as f32) * t).round() as i16)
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
        let frames = vec![[16384, -16384]; 1000];
        assert_eq!(resample(frames.clone(), 44100.0, 22050.0).len(), 500);
        assert_eq!(resample(frames.clone(), 22050.0, 22050.0), frames);
        assert!(resample(frames, 44100.0, 48000.0).iter().all(|f| *f == [16384, -16384]));
    }

    #[test]
    fn resampling_goes_between_full_scale_samples_without_wrapping() {
        let up = resample(vec![[i16::MIN, i16::MAX], [i16::MAX, i16::MIN]], 22050.0, 44100.0);
        assert_eq!(up, [[i16::MIN, i16::MAX], [-1, -1], [i16::MAX, i16::MIN], [i16::MAX, i16::MIN]]);
    }

    #[test]
    fn a_decoded_segment_takes_four_bytes_a_frame_and_no_spare_room() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../music/skillz1.ogg")).unwrap();
        for rate in [44100.0, 48000.0] {
            let t = decode_ogg(&bytes, rate).unwrap();
            assert_eq!(size_of_val(&t.frames[0]), 4);
            assert_eq!(t.frames.capacity(), t.frames.len(), "{rate}");
        }
    }

    #[test]
    fn a_real_music_file_decodes_to_stereo_at_the_asked_rate() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../music/skillz1.ogg")).unwrap();
        let t = decode_ogg(&bytes, 22050.0).unwrap();
        assert!(t.frames.len() > 22050);
        assert!(t.frames.iter().any(|f| f[0] != 0));
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        assert!(decode_ogg(b"not an ogg file", 22050.0).is_err());
    }
}
