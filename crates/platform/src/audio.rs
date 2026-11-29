//! Audio output and `.ogg` decoding: the device callback that runs `synth::mix::Mixer` (cpal natively; web, Android and iOS are stubs for now), and the handle the game talks to it through.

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

/// Web needs an AudioWorklet that runs the same `Mixer` on the shared wasm memory; not built yet.
#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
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
