//! Glue between the game's seams and the platform: cloud transport and save store over `platform`, and the audio thread fed from the game each frame.

use config::Config;
use engine_sim::surface::{ice_weight, SurfaceMix};
use game::audio::driving::{WheelIn, ROLL_LEFT};
use game::audio::engine_feed::{remote_frame, synth_config};
use game::audio::forest::FOREST;
use game::audio::library::{authored_files, same_song_ids};
use game::audio::lobby_hits::LobbyHits;
use game::audio::rolling::remote_rolling;
use game::audio::weather::WEATHER;
use game::audio::Context;
use game::cloud::net::{Poller, Raw, Req, Transport};
use game::save::Store;
use game::shell::update_check::{self, Check};
use game::world_systems::run::lobby::Pose;
use game::Game;
use platform::audio::{decode_ogg, AudioHandle, AudioOut};
use platform::{Job, Workers};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use synth::layer::LayerFrame;
use synth::mix::{silent_frames, silent_layers, Command, Cue, EngineFrame, Track, ENGINES, LAYERS, LAYERS_PER_CAR};
use synth::SynthConfig;

pub struct HttpTransport;

impl Transport for HttpTransport {
    fn start(&self, req: Req) -> Poller {
        let headers: Vec<(&str, &str)> = req.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let pending = platform::http::request(&req.method, &req.url, &headers, req.body);
        Box::new(move || pending.try_take().map(|r| r.map(|r| Raw { status: r.status, body: r.body })))
    }
}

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

pub fn start_update_check(current_build: i64) -> Option<Check> {
    let (web, ios) = (cfg!(target_arch = "wasm32"), cfg!(target_os = "ios"));
    update_check::applicable_on(false, web, ios, current_build).then(|| Check::start(&HttpTransport, current_build))
}

pub struct EngineUpdate {
    pub voices: Vec<(usize, SynthConfig)>,
    pub cues: Vec<(usize, Cue)>,
    pub frames: [EngineFrame; ENGINES],
    pub layers: [LayerFrame; LAYERS],
    pub seat_shots: Vec<Command>,
    pub muffle_hz: f32,
}

fn layers_of(car: usize) -> Range<usize> {
    car * LAYERS_PER_CAR..(car + 1) * LAYERS_PER_CAR
}

fn is_heard_from_a_seat(c: &Command) -> bool {
    matches!(c, Command::Beep { .. } | Command::Shot(_))
}

const AIRBORNE_M: f64 = 1.0;

struct Ear {
    at: [f32; 3],
    right: [f32; 3],
}

fn pan_from(ears: &[Ear], at: [f32; 3], cfg: &Config) -> f32 {
    let to = |ear: &Ear| [0, 1, 2].map(|i| at[i] - ear.at[i]);
    let length_sq = |v: [f32; 3]| v.iter().map(|a| a * a).sum::<f32>();
    let across = ears.iter().min_by(|a, b| length_sq(to(a)).total_cmp(&length_sq(to(b)))).map_or(0.0, |ear| {
        let to = to(ear);
        let along_right: f32 = (0..3).map(|i| to[i] * ear.right[i]).sum();
        along_right / length_sq(to).sqrt().max(1.0)
    });
    across * cfg.f64("sfx_side_pan") as f32
}

fn lobby_tyres(host: &Game, pose: &Pose, volume_db: f64, ears: &[Ear], cfg: &Config) -> LayerFrame {
    let Pose { id: _, car: _, stage: _, t: _, pos, rot: _, speed, steer: _, rpm: _, redline: _, throttle: _, gear: _, hp: _, brake: _, misfires: _, limiter_cuts: _, nitrous: _, engine_from: _, along_m: _ } = pose;
    let [x, y, z] = *pos;
    let (x, z) = (x as f64, z as f64);
    let too_far = volume_db <= cfg.f64("engine_audio_max_attenuation_db");
    if too_far || y as f64 - host.ground_height(x, z) > AIRBORNE_M {
        return LayerFrame::default();
    }
    let ground = &host.car.drivetrain.cfg;
    let snowy = ground.deep_snow_depth_m > 0.0;
    let surface = host.surface.as_ref().map_or(SurfaceMix::GRAVEL, |s| s.surface_at(x, z));
    let wheel = WheelIn {
        live: true,
        road: surface.road as f64,
        tarmac: surface.tarmac as f64,
        ice: ice_weight(snowy, surface.road, x, z, ground.ice_noise_freq_per_m, ground.ice_noise_cutoff),
        ..Default::default()
    };
    remote_rolling(*speed as f64, wheel, snowy, volume_db, pan_from(ears, *pos, cfg), cfg)
}

struct RemoteCar {
    slot: usize,
    car: String,
    engine_from: String,
    config: Config,
    hits: LobbyHits,
}

#[derive(Default)]
pub struct EngineMix {
    remotes: BTreeMap<String, RemoteCar>,
    slot_voices: [Option<SynthConfig>; ENGINES],
}

impl EngineMix {
    fn play_in_slot(&mut self, slot: usize, voice: SynthConfig, update: &mut EngineUpdate) {
        if self.slot_voices[slot].as_ref() != Some(&voice) {
            self.slot_voices[slot] = Some(voice.clone());
            update.voices.push((slot, voice));
        }
    }

    fn slot_for(&self, id: &str, first_remote: usize) -> Option<usize> {
        let taken = |slot: &usize| self.remotes.values().any(|r| r.slot == *slot);
        self.remotes.get(id).map(|r| r.slot).or_else(|| (first_remote..ENGINES).find(|slot| !taken(slot)))
    }

    pub fn frame(&mut self, games: &mut [&mut Game], seat_ids: &[String], host_menu_open: bool, now_s: f64) -> EngineUpdate {
        let mut update = EngineUpdate { voices: Vec::new(), cues: Vec::new(), frames: silent_frames(), layers: silent_layers(), seat_shots: Vec::new(), muffle_hz: 0.0 };
        let mut ears = Vec::new();
        let someone_playing = !host_menu_open || games[1..].iter().any(|g| !g.menu_up);
        if games.iter().all(|g| g.in_cockpit()) {
            update.muffle_hz = games[0].fitted.f64("sfx_cockpit_cutoff_hz") as f32;
        }
        for (i, game) in games.iter_mut().enumerate() {
            let ear = game.view().map(|v| {
                let (at, right) = (v.transform.origin, v.transform.basis.column(0));
                Ear { at: [at.x, at.y, at.z], right: [right.x, right.y, right.z] }
            });
            let camera = ear.as_ref().map(|e| e.at);
            ears.extend(ear);
            self.play_in_slot(i, synth_config(&game.fitted), &mut update);
            let heard_from_camera = i == 0 || game.systems.spectating().is_some();
            game.update_engine_audio(camera.filter(|_| heard_from_camera));
            let in_menu = if i == 0 { host_menu_open } else { game.menu_up };
            if let Some(mut f) = game.audio.take_engine_frame() {
                f.silent |= in_menu;
                update.frames[i] = f;
            }
            for (at, layer) in game.audio.take_layers().into_iter().flatten().enumerate() {
                let shared = matches!(at, WEATHER | FOREST) && someone_playing;
                if !in_menu || shared {
                    update.layers[layers_of(i)][at] = layer;
                }
            }
            for cue in game.audio.take_engine_cues() {
                update.cues.push((i, cue));
            }
            if i > 0 {
                update.seat_shots.extend(game.audio.take_commands().into_iter().filter(is_heard_from_a_seat));
            }
        }
        let host: &Game = games[0];
        let me = host.systems.lobby().map(|l| l.me().to_string()).unwrap_or_default();
        let active: Vec<(String, Pose)> = host
            .systems
            .remote()
            .iter()
            .filter_map(|(id, track)| {
                if *id == me || seat_ids.iter().any(|s| s == id) {
                    return None;
                }
                track.at(now_s).map(|pose| (id.clone(), pose))
            })
            .collect();
        self.remotes.retain(|id, remote| remote.slot >= games.len() && active.iter().any(|(a, _)| a == id));
        let cameras: Vec<[f32; 3]> = ears.iter().map(|e| e.at).collect();
        let mut crashes = Vec::new();
        for (id, pose) in &active {
            let Pose { id: _, car, stage: _, t: _, pos, rot: _, speed: _, steer: _, rpm: _, redline: _, throttle: _, gear: _, hp, brake: _, misfires: _, limiter_cuts: _, nitrous: _, engine_from, along_m: _ } = pose;
            let Some(slot) = self.slot_for(id, games.len()) else { continue };
            let same_sound = self.remotes.get(id).is_some_and(|v| v.car == *car && v.engine_from == *engine_from);
            if !same_sound {
                let Some(config) = host.engine_config_for_model(engine_from).or_else(|| host.engine_config_for_model(car)) else { continue };
                self.remotes.insert(id.clone(), RemoteCar { slot, car: car.clone(), engine_from: engine_from.clone(), config, hits: LobbyHits::default() });
            }
            let Some(remote) = self.remotes.get_mut(id) else { continue };
            let config = &remote.config;
            update.frames[slot] = remote_frame(pose, config, &cameras);
            let volume_db = update.frames[slot].volume_db;
            if let Some(noise) = remote.hits.step(*hp as f64, now_s, config) {
                if someone_playing && volume_db > config.f64("engine_audio_max_attenuation_db") {
                    crashes.push((noise.id, noise.gain_db + volume_db, pan_from(&ears, *pos, config)));
                }
            }
            if someone_playing {
                update.layers[layers_of(slot)][ROLL_LEFT] = lobby_tyres(host, pose, volume_db, &ears, config);
            }
            let voice = synth_config(config);
            self.play_in_slot(slot, voice, &mut update);
        }
        for (id, gain_db, pan) in crashes {
            games[0].audio.play_outside(id, gain_db, pan);
        }
        update
    }
}

pub fn attach_seat(game: &mut Game) {
    game.audio = game::audio::Audio::new(&game.config, 0, false, false);
    game.audio.seat = true;
}

#[derive(Default)]
struct MusicLoad {
    decoding: Vec<(u16, Job<Result<Track, String>>)>,
    ready: BTreeMap<u16, Arc<Track>>,
    lost: Vec<u16>,
}

impl MusicLoad {
    fn lose(&mut self, id: u16, problem: &str) {
        platform::warn(&format!("music track {id}: {problem}"));
        self.lost.push(id);
    }

    fn poll(&mut self) -> Vec<Command> {
        let mut commands = Vec::new();
        for (id, job) in std::mem::take(&mut self.decoding) {
            match job.try_take().map(|done| done.and_then(|track| track)) {
                None => self.decoding.push((id, job)),
                Some(Err(e)) => self.lose(id, &e),
                Some(Ok(track)) => {
                    let track = Arc::new(track);
                    self.ready.insert(id, track.clone());
                    commands.push(Command::Track { id, track });
                }
            }
        }
        if self.decoding.is_empty() {
            let ready = std::mem::take(&mut self.ready);
            for id in std::mem::take(&mut self.lost) {
                if let Some(track) = same_song_ids(id).find_map(|other| ready.get(&other)) {
                    commands.push(Command::Track { id, track: track.clone() });
                }
            }
        }
        commands
    }
}

pub struct Sound {
    out: AudioOut,
    handle: AudioHandle,
    music: MusicLoad,
    mix: EngineMix,
}

impl Sound {
    pub fn open() -> Result<Sound, String> {
        let (out, handle) = platform::audio::open()?;
        Ok(Sound { out, handle, music: MusicLoad::default(), mix: EngineMix::default() })
    }

    pub async fn load_music(&mut self, assets: &str) {
        let rate = self.handle.rate;
        let files = authored_files();
        let paths: Vec<String> = files.iter().map(|(_, f)| format!("{assets}/{f}")).collect();
        for ((id, _), bytes) in files.into_iter().zip(platform::load_many(&paths).await) {
            match bytes {
                Ok(bytes) => self.music.decoding.push((id, Workers::spawn(move || decode_ogg(&bytes, rate)))),
                Err(e) => self.music.lose(id, &e),
            }
        }
    }

    pub fn attach(&mut self, game: &mut Game, seed: i64) {
        game.audio = game::audio::Audio::new(&game.config, seed, false, true);
        self.handle.send(Command::StopMusic);
    }

    pub fn frame(&mut self, game: &mut Game, seat_games: &mut [&mut Game], seat_ids: &[String], ctx: Context) {
        for c in self.music.poll() {
            self.handle.send(c);
        }
        let now_ms = platform::now_ms();
        self.out.follow_default_device(now_ms);
        let now_s = now_ms / 1000.0;
        game.audio.update(now_s, ctx);
        let mut games: Vec<&mut Game> = std::iter::once(&mut *game).chain(seat_games.iter_mut().map(|g| &mut **g)).collect();
        let update = self.mix.frame(&mut games, seat_ids, ctx.menu_open, now_s);
        platform::audio::report_driving(game.run_driving() && !update.frames[0].silent);
        for (voice, cfg) in update.voices {
            self.handle.send(Command::Engine { voice, synth: Box::new(synth::Synth::new(&cfg, self.handle.rate)) });
        }
        for (voice, cue) in update.cues {
            self.handle.send(Command::Cue { voice, cue });
        }
        for c in game.audio.take_commands().into_iter().chain(update.seat_shots) {
            self.handle.send(c);
        }
        self.handle.muffle(update.muffle_hz);
        self.handle.publish(&update.frames, &update.layers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_sim::surface::{Surface, SurfaceMix};
    use game::camera::manager::{CameraManager, Mode};
    use game::camera::{ChaseCamera, ChaseParams};
    use physics::static_world::{TreeParams, Trees};
    use game::world_systems::run::lobby::Lobby;
    use physics::car::Car;
    use physics::testing::{baseline_car, synthetic_setup};
    use physics::world::GameWorld;
    use physics::Shape;

    fn game() -> Game {
        let template = physics::testing::template();
        let setup = synthetic_setup(&baseline_car(), &template);
        let mut gw = GameWorld::new();
        gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
        let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
        let mut g = Game::new(gw, car);
        g.tick(&Default::default());
        g
    }

    fn car_id(g: &Game, i: usize) -> String {
        g.catalogue.cars[i].get("id").and_then(|v| v.as_str()).unwrap().to_string()
    }

    #[test]
    fn a_music_segment_that_fails_to_load_plays_another_of_its_song() {
        let [undecodable, good, undownloaded, other_song] = [0, 1, 2, 4];
        let mut music = MusicLoad::default();
        music.lose(undownloaded, "download failed");
        music.lose(other_song, "download failed");
        music.decoding.push((undecodable, Workers::spawn(|| decode_ogg(b"not an ogg file", 22050.0))));
        music.decoding.push((good, Workers::spawn(|| Ok(Track { frames: vec![[16384; 2]; 8] }))));
        let mut sent = BTreeMap::new();
        let started = std::time::Instant::now();
        while !(music.decoding.is_empty() && music.lost.is_empty()) {
            assert!(started.elapsed().as_secs() < 20, "the decodes finish");
            for c in music.poll() {
                let Command::Track { id, track } = c else { panic!("only tracks") };
                sent.insert(id, track);
            }
            std::thread::yield_now();
        }
        assert_eq!(sent.keys().copied().collect::<Vec<_>>(), [undecodable, good, undownloaded], "a song with nothing loaded stays silent");
        assert!(sent.values().all(|t| Arc::ptr_eq(t, &sent[&good])));
    }

    #[test]
    fn every_lobby_member_can_have_an_engine_voice() {
        assert!(ENGINES >= game::world_systems::run::lobby::MAX_PLAYERS, "a full lobby needs one voice per player");
    }

    #[test]
    fn a_full_mixed_lobby_gives_each_player_a_voice() {
        let mut games = (0..4).map(|_| game()).collect::<Vec<_>>();
        let car = car_id(&games[0], 0);
        games[0].systems.enter_lobby(Lobby::host("CODE", "host"));
        let peers = ["peer1", "peer2", "peer3", "peer4"];
        for (k, id) in peers.iter().enumerate() {
            games[0].systems.remote_mut().unwrap().entry((*id).to_string()).or_default().push(Pose { id: (*id).to_string(), car: car.clone(), rpm: 3200.0 + k as f32 * 100.0, throttle: 0.6, speed: 15.0, pos: [100.0 + k as f32 * 10.0, 0.0, 0.0], ..Default::default() }, 1.0);
        }
        let mut mix = EngineMix::default();
        let mut refs: Vec<&mut Game> = games.iter_mut().collect();
        let seats = ["local2".to_string(), "local3".to_string(), "local4".to_string()];
        let up = mix.frame(&mut refs, &seats, false, 1.0);
        for i in 0..ENGINES {
            assert!(!up.frames[i].silent, "voice slot {i} sounds");
        }
        for i in 0..4 {
            assert_eq!(up.frames[i].volume_db, 0.0, "local cars play at normal volume");
        }
        for (k, _) in peers.iter().enumerate() {
            assert_eq!(up.frames[4 + k].inputs.rpm, (3200.0 + k as f32 * 100.0) as f64, "remote peer {k} drives its own voice");
        }
        let heard: std::collections::BTreeSet<usize> = up.voices.iter().map(|(v, _)| *v).collect();
        assert_eq!(heard, (0..ENGINES).collect(), "every local game and remote peer gets a voice");
    }

    #[test]
    fn every_local_game_gets_its_own_voice_at_normal_volume() {
        let (mut host, mut seat) = (game(), game());
        let mut mix = EngineMix::default();
        let mut games = vec![&mut host, &mut seat];
        let up = mix.frame(&mut games, &[], false, 1.0);
        assert_eq!(up.voices.iter().map(|(v, _)| *v).collect::<Vec<_>>(), [0, 1]);
        for slot in 0..2 {
            assert!(!up.frames[slot].silent, "slot {slot} sounds");
            assert_eq!(up.frames[slot].volume_db, 0.0, "local cars play at normal volume");
            assert!(up.frames[slot].inputs.rpm > 0.0);
        }
        let again = mix.frame(&mut games, &[], false, 1.0);
        assert!(again.voices.is_empty(), "voices are only sent when the engine changes");
    }

    #[test]
    fn a_seats_coin_and_stunt_beeps_are_heard_but_its_volumes_leave_the_mix_alone() {
        let (mut host, mut seat) = (game(), game());
        attach_seat(&mut seat);
        assert!(seat.audio.seat && !host.audio.seat, "a sound meant for everyone plays from the host alone");
        seat.audio.set_master_volume(0.0);
        seat.audio.play_beep(1600.0, 0.1, 0.0);
        let mut mix = EngineMix::default();
        let mut games = vec![&mut host, &mut seat];
        let up = mix.frame(&mut games, &[], false, 1.0);
        assert!(matches!(up.seat_shots[..], [Command::Beep { hz: 1600.0, .. }]), "only the beep, once");
        assert!(mix.frame(&mut games, &[], false, 1.0).seat_shots.is_empty());
        assert!(is_heard_from_a_seat(&Command::Shot(Default::default())));
    }

    #[test]
    fn a_car_gets_a_new_voice_when_its_engine_changes_and_only_then() {
        let mut host = game();
        let mut mix = EngineMix::default();
        assert_eq!(mix.frame(&mut [&mut host], &[], false, 1.0).voices.len(), 1, "the first voice");
        let cylinders = host.fitted.i64("engine_cylinders") + 1;
        host.fitted.set_num("engine_cylinders", cylinders as f64).unwrap();
        let voices = mix.frame(&mut [&mut host], &[], false, 1.0).voices;
        assert_eq!(voices.iter().map(|(slot, v)| (*slot, v.engine_cylinders)).collect::<Vec<_>>(), [(0, cylinders)]);
        assert!(mix.frame(&mut [&mut host], &[], false, 1.0).voices.is_empty());
    }

    #[test]
    fn a_seat_keeps_sounding_while_the_host_menu_is_open() {
        let (mut host, mut seat) = (game(), game());
        let mut mix = EngineMix::default();
        let mut games = vec![&mut host, &mut seat];
        let up = mix.frame(&mut games, &[], true, 1.0);
        assert!(up.frames[0].silent, "the host's menu silences the host's car");
        assert!(!up.frames[1].silent, "but not the seat's car");
    }

    fn moving_game() -> Game {
        let mut g = game();
        attach_seat(&mut g);
        g.car.vehicle.linear_velocity.z = 40.0;
        g
    }

    fn cars_heard(up: &EngineUpdate) -> Vec<usize> {
        (0..ENGINES).filter(|&car| up.layers[layers_of(car)].iter().any(|l| l.amp > 0.0)).collect()
    }

    #[test]
    fn each_local_car_fills_its_own_layers_and_only_its_players_menu_silences_them() {
        let (mut host, mut seat) = (moving_game(), moving_game());
        host.systems.enter_lobby(Lobby::host("CODE", "me"));
        host.systems.remote_mut().unwrap().entry("peer".into()).or_default().push(Pose { id: "peer".into(), rpm: 3200.0, ..Default::default() }, 1.0);
        let mut mix = EngineMix::default();
        let up = mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0);
        assert_eq!(cars_heard(&up), [0, 1]);
        assert_eq!(up.layers[layers_of(0)], up.layers[layers_of(1)], "the same car at the same speed");
        assert_eq!(cars_heard(&mix.frame(&mut [&mut host, &mut seat], &[], true, 1.0)), [1], "the host's menu");
        seat.menu_up = true;
        assert_eq!(cars_heard(&mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0)), [0], "the seat's menu");
        assert!(cars_heard(&mix.frame(&mut [&mut host, &mut seat], &[], true, 1.0)).is_empty());
    }

    #[test]
    fn the_weather_is_heard_while_anyone_is_driving_even_under_the_hosts_menu() {
        let (mut host, mut seat) = (moving_game(), moving_game());
        host.audio.seat = false;
        host.show_weather("storm");
        let tree = |z: f32| [1.0, 0.0, 0.0, 5.0, 0.0, 8.0, 0.0, 0.0, 0.0, 0.0, 1.0, z];
        let standing: Vec<f32> = (0..40).flat_map(|i| tree(i as f32 * 0.5)).collect();
        host.trees = Some(Trees::new(standing, vec![0, 40], 1, 100.0, TreeParams::from_config(&host.config.to_json())));
        host.fitted.set_num("sfx_layer_floor_db", -200.0).unwrap();
        host.tick_no += 60;
        let mut mix = EngineMix::default();
        let playing = mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0);
        assert!(playing.layers[WEATHER].amp > 0.0 && playing.layers[FOREST].amp > 0.0);
        let up = mix.frame(&mut [&mut host, &mut seat], &[], true, 1.0);
        assert_eq!([WEATHER, FOREST].map(|l| up.layers[l]), [WEATHER, FOREST].map(|l| playing.layers[l]));
        assert!((0..LAYERS_PER_CAR).filter(|l| ![WEATHER, FOREST].contains(l)).all(|l| up.layers[l].amp == 0.0), "the host's own car stays quiet");
        seat.menu_up = true;
        assert!(cars_heard(&mix.frame(&mut [&mut host, &mut seat], &[], true, 1.0)).is_empty());
        assert!(cars_heard(&mix.frame(&mut [&mut host], &[], true, 1.0)).is_empty());
    }

    #[test]
    fn the_world_is_muffled_only_when_every_local_player_sits_in_the_cockpit() {
        let (mut host, mut seat) = (listener(0.0), listener(0.0));
        host.fitted.set_num("sfx_cockpit_cutoff_hz", 1234.0).unwrap();
        let mut mix = EngineMix::default();
        let look = |game: &mut Game, mode: Mode| assert!(game.cameras.as_mut().unwrap().set_mode(mode as i64));
        assert_eq!(mix.frame(&mut [&mut host], &[], false, 1.0).muffle_hz, 0.0);
        look(&mut host, Mode::Cockpit);
        assert_eq!(mix.frame(&mut [&mut host], &[], false, 1.0).muffle_hz, 1234.0);
        assert_eq!(mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0).muffle_hz, 0.0, "the seat is outside");
        look(&mut seat, Mode::Cockpit);
        assert_eq!(mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0).muffle_hz, 1234.0);
        look(&mut host, Mode::Bonnet);
        assert_eq!(mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0).muffle_hz, 0.0, "the host is outside");
    }

    #[test]
    fn a_dead_engine_leaves_the_cars_other_sounds_on() {
        let mut host = moving_game();
        host.car.drivetrain.engine.killed = true;
        let up = EngineMix::default().frame(&mut [&mut host], &[], false, 1.0);
        assert!(up.frames[0].silent);
        assert_eq!(cars_heard(&up), [0]);
    }

    #[test]
    fn a_seats_parked_car_is_left_behind_while_it_watches_a_distant_player() {
        let (mut host, mut seat) = (game(), game());
        seat.systems.enter_lobby(Lobby::host("CODE", "seat"));
        seat.systems.remote_mut().unwrap().entry("friend".into()).or_default().push(Pose { id: "friend".into(), pos: [900.0, 0.0, 0.0], ..Default::default() }, 1.0);
        seat.systems.net_now = 1.0;
        let mut chase = ChaseCamera::new(ChaseParams::from_config(&seat.config, 9.8));
        chase.transform.origin.x = 900.0;
        seat.chase = Some(chase);
        let mut mix = EngineMix::default();
        let mut own_volume = |seat: &mut Game| mix.frame(&mut [&mut host, seat], &[], false, 1.0).frames[1].volume_db;
        assert_eq!(own_volume(&mut seat), 0.0, "driving, its own car is at normal volume");
        seat.systems.start_run(game::world_systems::run::Run::new("car", "rival", 1.0, 1, game::world_systems::run::Params::from_config(&seat.config)));
        seat.systems.watch("friend");
        assert!(own_volume(&mut seat) < -20.0, "watching, its own car is far from the camera");
    }

    #[test]
    fn a_peer_keeps_its_voice_when_the_players_before_it_change() {
        let (mut host, mut seat, mut third) = (game(), game(), game());
        host.systems.enter_lobby(Lobby::host("CODE", "host"));
        let sound_of = |g: &Game, car: &str| synth_config(&g.engine_config_for_model(car).unwrap());
        let first = car_id(&host, 0);
        let other = (1..host.catalogue.cars.len()).map(|i| car_id(&host, i)).find(|c| sound_of(&host, c) != sound_of(&host, &first)).expect("two cars that sound different");
        let theirs = sound_of(&host, &other);
        let join = |host: &mut Game, id: &str, car: &str, rpm: f32| host.systems.remote_mut().unwrap().entry(id.into()).or_default().push(Pose { id: id.into(), car: car.into(), rpm, ..Default::default() }, 1.0);
        join(&mut host, "peer_b", &first, 3100.0);
        join(&mut host, "peer_c", &other, 3200.0);
        let mut mix = EngineMix::default();
        let up = mix.frame(&mut [&mut host], &[], false, 1.0);
        assert_eq!(up.frames[2].inputs.rpm, 3200.0);
        assert!(up.voices.contains(&(2, theirs.clone())));

        host.systems.remote_mut().unwrap().remove("peer_b");
        let up = mix.frame(&mut [&mut host], &[], false, 1.0);
        assert_eq!((up.frames[2].inputs.rpm, up.frames[1].silent), (3200.0, true), "after the player ahead of it leaves");
        assert!(up.voices.is_empty(), "nobody's engine restarts");

        join(&mut host, "peer_a", &first, 3300.0);
        let up = mix.frame(&mut [&mut host], &[], false, 1.0);
        assert_eq!((up.frames[1].inputs.rpm, up.frames[2].inputs.rpm), (3300.0, 3200.0), "a new player takes the free voice");
        assert!(up.voices.is_empty(), "nobody's engine restarts");

        let up = mix.frame(&mut [&mut host, &mut seat, &mut third], &[], false, 1.0);
        let slot_of = |rpm: f64| (3..ENGINES).find(|s| up.frames[*s].inputs.rpm == rpm && !up.frames[*s].silent);
        assert!(slot_of(3300.0).is_some(), "peers make room for local players");
        let moved = slot_of(3200.0).expect("peers make room for local players");
        assert!(up.voices.contains(&(moved, theirs)), "and take their engine along");
    }

    #[test]
    fn a_peer_with_a_swapped_engine_sounds_like_the_car_the_engine_came_from() {
        let mut host = game();
        host.systems.enter_lobby(Lobby::host("CODE", "host"));
        let sound_of = |g: &Game, car: &str| synth_config(&g.engine_config_for_model(car).unwrap());
        let car = car_id(&host, 0);
        let donor = (1..host.catalogue.cars.len()).map(|i| car_id(&host, i)).find(|c| sound_of(&host, c) != sound_of(&host, &car)).expect("two cars that sound different");
        let (own, swapped) = (sound_of(&host, &car), sound_of(&host, &donor));
        let mut mix = EngineMix::default();
        let mut hear = |t: f64, engine_from: &str| {
            host.systems.remote_mut().unwrap().entry("peer".into()).or_default().push(Pose { id: "peer".into(), t, stage: t as usize, car: car.clone(), engine_from: engine_from.into(), rpm: 3200.0, ..Default::default() }, t);
            mix.frame(&mut [&mut host], &[], false, t).voices.into_iter().find(|(slot, _)| *slot == 1).map(|(_, voice)| voice)
        };
        assert_eq!(hear(1.0, ""), Some(own.clone()));
        assert_eq!(hear(2.0, &donor), Some(swapped), "the engine changed, the car did not");
        assert_eq!(hear(3.0, "no such car"), Some(own), "an unknown donor means the car's own engine");
    }

    #[test]
    fn a_remote_peer_gets_a_voice_from_its_pose_and_a_local_ghost_does_not() {
        let (mut host, mut seat) = (game(), game());
        let (car, car2) = (car_id(&host, 0), car_id(&host, 1));
        host.systems.enter_lobby(Lobby::host("CODE", "host"));
        host.systems.remote_mut().unwrap().entry("peer".into()).or_default().push(Pose { id: "peer".into(), t: 1.0, car: car.clone(), rpm: 3200.0, throttle: 0.6, speed: 15.0, pos: [100.0, 0.0, 0.0], ..Default::default() }, 1.0);
        host.systems.remote_mut().unwrap().entry("local2".into()).or_default().push(Pose { id: "local2".into(), t: 1.0, car: car.clone(), rpm: 1200.0, ..Default::default() }, 1.0);
        let ids = vec!["local2".to_string()];
        let mut mix = EngineMix::default();
        let up = mix.frame(&mut [&mut host, &mut seat], &ids, false, 1.0);
        assert_eq!(up.frames[2].inputs.rpm, 3200.0, "peer pose drives slot 2");
        assert!(up.voices.iter().any(|(v, _)| *v == 2), "the peer gets its own synth voice");
        assert!(up.frames[3].silent, "the local seat's ghost is not a second voice");
        if car2 != car {
            host.systems.remote_mut().unwrap().get_mut("peer").unwrap().push(Pose { id: "peer".into(), t: 2.0, car: car2, rpm: 3200.0, throttle: 0.6, speed: 15.0, pos: [100.0, 0.0, 0.0], ..Default::default() }, 2.0);
            let up = mix.frame(&mut [&mut host, &mut seat], &ids, false, 2.0);
            assert!(up.voices.iter().any(|(v, _)| *v == 2), "a new car gets a new voice");
        }
    }

    fn listener(x: f32) -> Game {
        let mut g = game();
        attach_seat(&mut g);
        let mut chase = ChaseCamera::new(ChaseParams::from_config(&g.config, 9.8));
        chase.transform.origin.x = x;
        g.chase = Some(chase);
        g.cameras = Some(CameraManager::new(&g.config, None));
        g.systems.enter_lobby(Lobby::host("CODE", "me"));
        g
    }

    fn driving_past(x: f32) -> Pose {
        Pose { id: "peer".into(), rpm: 3200.0, speed: 20.0, pos: [x, 0.6, 0.0], ..Default::default() }
    }

    fn join(host: &mut Game, pose: Pose) {
        let car = car_id(host, 0);
        host.systems.remote_mut().unwrap().entry(pose.id.clone()).or_default().push(Pose { car, ..pose }, 1.0);
    }

    fn tyres(up: &EngineUpdate, slot: usize) -> LayerFrame {
        up.layers[layers_of(slot)][ROLL_LEFT]
    }

    fn hears(pose: Pose) -> LayerFrame {
        let mut host = listener(0.0);
        join(&mut host, pose);
        tyres(&EngineMix::default().frame(&mut [&mut host], &[], false, 1.0), 1)
    }

    #[test]
    fn a_lobby_car_is_panned_to_the_side_it_is_on() {
        assert!(hears(driving_past(5.0)).pan > 0.0, "to the camera's right");
        assert!(hears(driving_past(-5.0)).pan < 0.0, "to the camera's left");
    }

    #[test]
    fn a_lobby_car_sends_only_rolling_and_fades_with_distance_until_silent() {
        let mut host = listener(0.0);
        join(&mut host, driving_past(5.0));
        let up = EngineMix::default().frame(&mut [&mut host], &[], false, 1.0);
        assert!(up.layers[layers_of(1)][1..].iter().all(|l| l.amp == 0.0));
        let heard_at = |x: f32| {
            let mut host = listener(0.0);
            for (key, value) in [("engine_audio_ref_distance_m", 10.0), ("engine_audio_max_attenuation_db", -40.0), ("sfx_layer_floor_db", -200.0)] {
                host.authored.set_num(key, value).unwrap();
            }
            join(&mut host, driving_past(x));
            tyres(&EngineMix::default().frame(&mut [&mut host], &[], false, 1.0), 1)
        };
        let (near, far) = (heard_at(5.0), heard_at(60.0));
        assert!(near.amp > far.amp && far.amp > 0.0);
        assert_eq!(heard_at(5000.0), LayerFrame::default());
    }

    #[test]
    fn a_parked_or_flying_lobby_car_has_no_tyre_noise() {
        assert_eq!(hears(Pose { speed: 0.0, ..driving_past(5.0) }), LayerFrame::default());
        assert_eq!(hears(Pose { pos: [5.0, 3.0, 0.0], ..driving_past(5.0) }), LayerFrame::default());
    }

    #[test]
    fn a_lobby_car_rolls_on_the_ground_under_it() {
        struct Tarmac;
        impl Surface for Tarmac {
            fn surface_at(&self, x: f64, _z: f64) -> SurfaceMix {
                SurfaceMix { road: 1.0, tarmac: if x > 0.0 { 1.0 } else { 0.0 } }
            }
        }
        let on = |x: f32, snow: f64| {
            let mut host = listener(0.0);
            host.surface = Some(Box::new(Tarmac));
            host.car.drivetrain.cfg.deep_snow_depth_m = snow;
            join(&mut host, driving_past(x));
            tyres(&EngineMix::default().frame(&mut [&mut host], &[], false, 1.0), 1)
        };
        let (gravel, tarmac, snow) = (on(-5.0, 0.0), on(5.0, 0.0), on(5.0, 0.1));
        assert_ne!(gravel.hz, tarmac.hz);
        assert_ne!(snow.hz, tarmac.hz);
        assert_eq!(gravel.hz, hears(driving_past(-5.0)).hz, "no level means gravel");
    }

    #[test]
    fn a_lobby_car_too_far_to_hear_costs_no_ground_lookup() {
        struct Unread;
        impl Surface for Unread {
            fn surface_at(&self, _x: f64, _z: f64) -> SurfaceMix {
                panic!("the ground was read")
            }
        }
        let mut host = listener(0.0);
        host.surface = Some(Box::new(Unread));
        join(&mut host, driving_past(10_000.0));
        EngineMix::default().frame(&mut [&mut host], &[], false, 1.0);
    }

    #[test]
    fn two_local_players_hear_a_lobby_car_once_from_the_nearer_one() {
        let (mut host, mut seat) = (listener(0.0), listener(60.0));
        join(&mut host, driving_past(65.0));
        join(&mut host, Pose { id: "local2".into(), ..driving_past(65.0) });
        let up = EngineMix::default().frame(&mut [&mut host, &mut seat], &["local2".to_string()], false, 1.0);
        let heard: Vec<usize> = (0..ENGINES).filter(|&car| tyres(&up, car).amp > 0.0).collect();
        assert_eq!(heard, [2], "one lobby car, and no second one for the seat's ghost");
        assert_eq!(tyres(&up, 2), hears(driving_past(5.0)), "as near as it is to the seat");
    }

    #[test]
    fn lobby_tyres_are_silent_only_when_every_local_player_is_in_a_menu() {
        let (mut host, mut seat) = (listener(0.0), listener(0.0));
        join(&mut host, driving_past(5.0));
        let mut mix = EngineMix::default();
        assert!(tyres(&mix.frame(&mut [&mut host, &mut seat], &[], true, 1.0), 2).amp > 0.0, "the seat is still playing");
        seat.menu_up = true;
        assert!(tyres(&mix.frame(&mut [&mut host, &mut seat], &[], false, 1.0), 2).amp > 0.0, "the host is still playing");
        assert_eq!(tyres(&mix.frame(&mut [&mut host, &mut seat], &[], true, 1.0), 2), LayerFrame::default());
    }

    #[test]
    fn a_lobby_car_that_stops_sending_or_leaves_goes_silent() {
        let mut host = listener(0.0);
        join(&mut host, driving_past(5.0));
        let mut mix = EngineMix::default();
        assert!(tyres(&mix.frame(&mut [&mut host], &[], false, 1.2), 1).amp > 0.0, "a late message holds it");
        assert_eq!(tyres(&mix.frame(&mut [&mut host], &[], false, 5.0), 1), LayerFrame::default());
        host.systems.remote_mut().unwrap().clear();
        assert_eq!(tyres(&mix.frame(&mut [&mut host], &[], false, 1.0), 1), LayerFrame::default());
    }

    fn crash(host: &mut Game, x: f32, mix: &mut EngineMix, host_menu_open: bool) -> Vec<(f32, f32)> {
        let car = car_id(host, 0);
        let mut shots = Vec::new();
        host.audio.take_commands();
        for i in 0..60 {
            let now = 1.0 + i as f64 / 60.0;
            let hp = if i < 20 { 1.0 } else { 0.5 };
            host.systems.remote_mut().unwrap().entry("peer".into()).or_default().push(Pose { car: car.clone(), t: now, hp, speed: 0.0, ..driving_past(x) }, now);
            mix.frame(&mut [&mut *host], &[], host_menu_open, now);
            shots.extend(host.audio.take_commands().into_iter().filter_map(|c| match c {
                Command::Shot(s) => {
                    assert!(s.outside, "a cockpit muffles it");
                    Some((s.gain, s.pan))
                }
                _ => None,
            }));
        }
        shots
    }

    #[test]
    fn a_lobby_cars_crash_is_heard_from_its_side_and_quieter_further_away() {
        let hear = |x: f32| {
            let shots = crash(&mut listener(0.0), x, &mut EngineMix::default(), false);
            assert_eq!(shots.len(), 1, "at {x}");
            shots[0]
        };
        let (right, left, far) = (hear(5.0), hear(-5.0), hear(60.0));
        assert!(right.1 > 0.0 && left.1 < 0.0);
        assert!(far.0 > 0.0 && far.0 < right.0);
    }

    #[test]
    fn a_crash_under_every_players_menu_is_dropped_and_not_played_later() {
        let mut host = listener(0.0);
        let mut mix = EngineMix::default();
        assert!(crash(&mut host, 5.0, &mut mix, true).is_empty());
        mix.frame(&mut [&mut host], &[], false, 2.0);
        assert!(!host.audio.take_commands().iter().any(|c| matches!(c, Command::Shot(_))));
    }

    #[test]
    fn a_lobby_driver_changing_car_is_not_a_crash() {
        let mut host = listener(0.0);
        let cars = [car_id(&host, 0), car_id(&host, 1)];
        let mut mix = EngineMix::default();
        host.audio.take_commands();
        for i in 0..40 {
            let now = 1.0 + i as f64 / 60.0;
            let (car, hp) = if i < 20 { (&cars[0], 1.0) } else { (&cars[1], 0.4) };
            host.systems.remote_mut().unwrap().entry("peer".into()).or_default().push(Pose { car: car.clone(), t: now, hp, ..driving_past(5.0) }, now);
            mix.frame(&mut [&mut host], &[], false, now);
        }
        assert!(!host.audio.take_commands().iter().any(|c| matches!(c, Command::Shot(_))));
    }
}
