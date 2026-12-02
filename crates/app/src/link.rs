//! Glue between the game's seams and the platform: cloud transport and save store over `platform`, and the audio thread fed from the game each frame.

use game::audio::library::authored_files;
use game::audio::Context;
use game::cloud::net::{Poller, Raw, Req, Transport};
use game::save::Store;
use game::shell::update_check::{self, Check};
use game::Game;
use platform::audio::{decode_ogg, AudioHandle, AudioOut};
use platform::{Job, Workers};
use std::sync::Arc;
use synth::mix::{Command, Track};

pub struct HttpTransport;

impl Transport for HttpTransport {
    fn start(&self, req: Req) -> Poller {
        let headers: Vec<(&str, &str)> = req.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let pending = platform::http::request(&req.method, &req.url, &headers, req.body);
        Box::new(move || pending.try_take().map(|r| r.map(|r| Raw { status: r.status, body: r.body })))
    }
}

/// The save and cloud blobs, kept in `platform::Storage`.
pub struct PlatformStore(pub platform::storage::Storage);

impl Store for PlatformStore {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.set(key, value)
    }
    fn remove(&self, key: &str) {
        self.0.remove(key)
    }
}

/// The "newer build" check: none where it does not apply; `poll` each frame until it yields the latest build.
pub fn start_update_check(current_build: i64) -> Option<Check> {
    let (web, ios) = (cfg!(target_arch = "wasm32"), cfg!(target_os = "ios"));
    update_check::applicable_on(false, web, ios, current_build).then(|| Check::start(&HttpTransport, current_build))
}

/// The open audio device, the music still decoding on workers, and the game's side of the command ring.
pub struct Sound {
    _out: AudioOut,
    handle: AudioHandle,
    decoding: Vec<(u16, Job<Result<Track, String>>)>,
}

impl Sound {
    pub fn open() -> Result<Sound, String> {
        let (_out, handle) = platform::audio::open()?;
        Ok(Sound { _out, handle, decoding: Vec::new() })
    }

    /// Reads every song segment under `assets` and decodes it on a worker; tracks reach the mixer as they finish.
    pub async fn load_music(&mut self, assets: &str) {
        let rate = self.handle.rate;
        let files = authored_files();
        let paths: Vec<String> = files.iter().map(|(_, f)| format!("{assets}/{f}")).collect();
        for ((id, _), bytes) in files.into_iter().zip(platform::load_many(&paths).await) {
            if let Ok(bytes) = bytes {
                self.decoding.push((id, Workers::spawn(move || decode_ogg(&bytes, rate))));
            }
        }
    }

    /// Gives `game` real (non-headless) audio; the engine's voice follows with the next `frame`.
    pub fn attach(&mut self, game: &mut Game, seed: i64) {
        game.audio = game::audio::Audio::new(&game.config, seed, false, true);
        // A restart (e.g. after wiping progress) gets a fresh director that knows nothing of the song still playing.
        self.handle.send(Command::StopMusic);
    }

    /// One frame: music decisions, the engine state and everything queued reach the audio thread.
    pub fn frame(&mut self, game: &mut Game, ctx: Context) {
        self.decoding.retain(|(id, job)| match job.try_take() {
            None => true,
            Some(done) => {
                if let Ok(track) = done {
                    self.handle.send(Command::Track { id: *id, track: Arc::new(track) });
                }
                false
            }
        });
        game.audio.update(platform::now_ms() / 1000.0, ctx);
        let camera = game.view().map(|v| [v.transform.origin.x, v.transform.origin.y, v.transform.origin.z]);
        if let Some(voice) = game.audio.engine.new_voice(&game.fitted) {
            self.handle.send(Command::Engine(Box::new(synth::Synth::new(&voice, self.handle.rate))));
        }
        game.update_engine_audio(camera);
        for c in game.audio.take_commands() {
            self.handle.send(c);
        }
        if let Some(mut f) = game.audio.take_engine_frame() {
            f.silent |= ctx.menu_open;
            self.handle.publish(&f);
        }
    }
}
