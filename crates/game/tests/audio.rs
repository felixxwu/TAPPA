//! Music director logic, beeps and the `audio` trace row, all on synthetic songs.

use config::Config;
use engine_sim::config::EngineConfig;
use engine_sim::engine::Engine;
use game::audio::buses::{self, Bus};
use game::audio::engine_feed::{local_frame, remote_frame};
use game::world_systems::run::lobby::Pose;
use game::audio::library::{Library, Song};
use game::audio::music_director::{Context, Fire, MusicAction, MusicDirector};
use game::audio::sounds::Sound;
use game::audio::{schedule, sounds, Audio};
use gdcompat::streams::make_stream;
use physics::testing::{baseline_car, synthetic_setup};
use physics::car::Car;
use physics::world::GameWorld;
use physics::Shape;
use synth::mix::{Command, Cue};
use synth::shot::Shot;

fn library() -> Library {
    let song = |id: &str, bpm: f64| Song { id: id.into(), bpm, segments: 4, title: id.into() };
    Library { songs: vec![song("a", 170.0), song("b", 160.0), song("m", 168.0), song("n", 150.0)], menu_pool: vec!["m".into(), "n".into()], rally_pool: vec!["a".into(), "b".into()] }
}

fn director() -> MusicDirector {
    MusicDirector::new(library(), make_stream(1, "music", 0), 0.5, 0.4)
}

fn fire_once(d: &mut MusicDirector) -> Fire {
    let bpm = d.library.song(&d.requested_song).unwrap().bpm;
    d.advance(schedule::fire_start(d.next_handoff, bpm)).unwrap()
}

#[test]
fn an_idle_director_never_fires() {
    assert_eq!(director().advance(123.0), None);
}

#[test]
fn seeding_starts_segment_zero_and_sets_the_first_handoff() {
    let mut d = director();
    d.seed_grid(5.0, "a");
    assert_eq!((d.current_song.as_str(), d.current_segment), ("a", 0));
    assert!((d.next_handoff - schedule::seed_handoff(5.0, 170.0)).abs() < 1e-9);
}

#[test]
fn segments_play_in_order_and_wrap_one_loop_body_apart() {
    let mut d = director();
    d.seed_grid(0.0, "a");
    let body = schedule::loop_body_sec(170.0);
    for want in [1, 2, 3, 0] {
        let before = d.next_handoff;
        let f = fire_once(&mut d);
        assert_eq!((f.song.as_str(), f.segment), ("a", want));
        assert!((d.next_handoff - before - body).abs() < 1e-9);
    }
}

#[test]
fn a_song_change_waits_for_the_handoff_then_restarts_at_segment_zero() {
    let mut d = director();
    d.seed_grid(0.0, "a");
    fire_once(&mut d);
    fire_once(&mut d);
    d.requested_song = "b".into();
    let at = schedule::fire_start(d.next_handoff, 160.0);
    assert_eq!(d.advance(at - 0.01), None);
    assert_eq!(d.current_song, "a");
    let f = d.advance(at).unwrap();
    assert_eq!((f.song.as_str(), f.segment), ("b", 0));
    assert_eq!((d.current_song.as_str(), d.current_segment), ("b", 0));
}

#[test]
fn a_late_start_skips_only_into_the_lead_in() {
    let mut d = director();
    d.seed_grid(0.0, "a");
    let at = d.next_handoff - schedule::lead_in_sec(170.0) + 0.03;
    assert!((d.advance(at).unwrap().from_offset - 0.03).abs() < 1e-9);
    let start = 10.0;
    assert!(schedule::late_by(start + 1e6, start, 170.0) < schedule::lead_in_sec(170.0));
    assert_eq!(schedule::late_by(start - 5.0, start, 170.0), 0.0);
}

#[test]
fn catching_up_after_a_stall_lands_ahead_of_now_on_a_loop_boundary() {
    let (h, now, bpm) = (100.0, 100.0 + schedule::loop_body_sec(170.0) * 3.5, 170.0);
    let c = schedule::catch_up(h, now, bpm);
    assert!(c >= now);
    let loops = (c - h) / schedule::loop_body_sec(bpm);
    assert!((loops - loops.round()).abs() < 1e-9);
}

#[test]
fn the_context_picks_a_song_once_and_only_requests_changes() {
    let mut d = director();
    d.update_for_context(true);
    let menu = d.requested_song.clone();
    assert!(d.library.menu_pool.contains(&menu));
    d.update_for_context(true);
    assert_eq!(d.requested_song, menu);
    d.update_for_context(false);
    assert!(d.library.rally_pool.contains(&d.requested_song));
}

#[test]
fn a_headless_director_moves_its_state_but_launches_nothing() {
    let mut d = director();
    d.update_for_context(false);
    d.tick(100.0, Context { in_scene: true, ..Default::default() });
    assert!(!d.current_song.is_empty());
    assert!(d.actions.is_empty());
    d.audible = true;
    d.current_song.clear();
    d.requested_song.clear();
    d.update_for_context(false);
    assert!(matches!(d.actions.as_slice(), [MusicAction::Launch(Fire { segment: 0, .. })]));
}

#[test]
fn a_loading_screen_re_picks_a_different_song() {
    let mut d = director();
    d.update_for_context(false);
    let first = d.requested_song.clone();
    d.tick(1.0, Context { in_scene: true, loading: true, ..Default::default() });
    d.tick(1.1, Context { in_scene: true, ..Default::default() });
    assert_ne!(d.requested_song, first);
}

#[test]
fn a_stall_stops_the_music_and_a_stable_stretch_resumes_it_on_a_fresh_grid() {
    let mut d = director();
    d.stall_recovery = true;
    d.audible = true;
    let ctx = Context { in_scene: true, ..Default::default() };
    d.tick(1.0, ctx);
    d.tick(1.016, ctx);
    assert!(!d.current_song.is_empty());
    d.actions.clear();
    d.tick(3.0, ctx);
    assert!(d.suspended());
    assert!(d.current_song.is_empty());
    assert_eq!(d.actions, [MusicAction::StopAll]);
    d.tick(3.1, ctx);
    assert!(d.suspended());
    d.tick(3.3, ctx);
    d.tick(3.5, ctx);
    assert!(!d.suspended());
    assert!(!d.current_song.is_empty());
    assert!((d.next_handoff - schedule::seed_handoff(3.5, d.library.song(&d.current_song).unwrap().bpm)).abs() < 1e-9);
}

#[test]
fn a_stall_while_loading_does_not_resume() {
    let mut d = director();
    d.stall_recovery = true;
    d.tick(1.0, Context::default());
    d.tick(5.0, Context::default());
    d.tick(5.3, Context::default());
    d.tick(5.6, Context { loading: true, ..Default::default() });
    assert!(d.suspended());
}

#[test]
fn trace_state_reports_the_director() {
    let mut d = director();
    d.seed_grid(0.0, "a");
    let s = d.trace_state();
    assert_eq!(s["song"], "a");
    assert_eq!(s["segment"], 0);
    assert_eq!(s["suspended"], false);
    assert!(s["next_handoff"].as_f64().unwrap() > 0.0);
}

fn audio(headless: bool) -> Audio {
    Audio::new(&Config::defaults(), 7, headless, false)
}

#[test]
fn volume_setters_clamp_and_move_the_bus() {
    let mut a = audio(false);
    assert_eq!(a.set_music_volume(1.5), 1.0);
    assert!(a.buses.db(Bus::Music).unwrap().abs() < 1e-9);
    assert_eq!(a.set_music_volume(-0.5), 0.0);
    assert!(a.buses.db(Bus::Music).unwrap() < -60.0);
    let half = a.set_music_volume(0.5);
    assert_eq!(half, 0.5);
    assert!(a.take_commands().iter().any(|c| matches!(c, Command::BusDb { bus: Bus::Music, .. })));
}

#[test]
fn the_master_bus_mutes_at_zero_and_unmutes_above() {
    let mut a = audio(true);
    a.take_commands();
    a.set_master_volume(0.0);
    assert!(a.take_commands().iter().any(|c| matches!(c, Command::BusMute { bus: Bus::Master, mute: true })));
    a.set_master_volume(0.3);
    assert!(a.take_commands().iter().any(|c| matches!(c, Command::BusMute { bus: Bus::Master, mute: false })));
}

#[test]
fn full_master_slider_sits_at_the_configured_top_level() {
    let mut a = audio(true);
    a.set_master_volume(1.0);
    let top = Config::defaults().f64("master_slider_top_db");
    assert!((a.buses.db(Bus::Master).unwrap() - top).abs() < 1e-9);
}

#[test]
fn slider_levels_stay_proportional_to_perceived_loudness_at_any_top() {
    let loudness = |db: f64| 2f64.powf(db / 10.0);
    for top in [0.0, -6.0, -20.0] {
        let mut b = buses::Buses::default();
        let per_position: Vec<f64> = [0.25, 0.5, 0.75, 1.0].iter().map(|&x| loudness(b.set_slider(Bus::Master, x, top).unwrap()) / x).collect();
        assert!(per_position.iter().all(|r| (r / per_position[0] - 1.0).abs() < 0.01));
    }
}

#[test]
fn a_headless_game_has_only_master_and_sfx_buses() {
    let row = audio(true).row(3);
    assert_eq!(row["tick"], 3);
    assert!(row["buses"]["Master"].is_number() && row["buses"]["SFX"].is_number());
    assert!(row["buses"]["Music"].is_null() && row["buses"]["Engine"].is_null());
    assert!(audio(false).row(0)["buses"]["Engine"].is_number());
    assert_eq!(buses::ALL.map(buses::name), ["Master", "Music", "Engine", "SFX"]);
}

#[test]
fn a_headless_beep_queues_no_command() {
    let mut a = audio(true);
    assert!(!a.play_beep(0.0, 0.0, 0.0));
    assert!(a.take_commands().iter().all(|c| !matches!(c, Command::Beep { .. })));
}

#[test]
fn a_beep_with_defaults_fills_them_in_and_an_audible_one_queues_a_command() {
    let mut a = audio(false);
    let s = a.beep_spec(0.0, 0.0, 0.0).unwrap();
    assert!(s.hz > 0.0 && s.sec > 0.0);
    assert_eq!(a.beep_spec(500.0, 0.0, 2.0).unwrap().hz, 500.0);
    assert!(a.beep_spec(500.0, 0.0, 2.0).unwrap().db > a.beep_spec(500.0, 0.0, 0.0).unwrap().db);
    a.take_commands();
    assert!(a.play_beep(0.0, 0.0, 0.0));
    assert!(matches!(a.take_commands()[..], [Command::Beep { .. }]));
}

#[test]
fn a_disabled_sfx_config_makes_no_sound() {
    let mut cfg = Config::defaults();
    cfg.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    let mut a = Audio::new(&cfg, 1, false, false);
    assert!(a.beep_spec(0.0, 0.0, 0.0).is_none());
    assert!(!a.play_beep(0.0, 0.0, 0.0));
    assert!(a.take_commands().iter().all(|c| !matches!(c, Command::Beep { .. })));
}

#[test]
fn music_updates_become_play_and_stop_commands() {
    let mut a = audio(false);
    a.take_commands();
    a.update(10.0, Context { in_scene: true, ..Default::default() });
    let cmds = a.take_commands();
    assert!(cmds.iter().any(|c| matches!(c, Command::PlayTrack { from_sec, .. } if *from_sec == 0.0)));
    a.update(10.016, Context { in_scene: true, loading: true, ..Default::default() });
    assert!(a.take_commands().iter().any(|c| matches!(c, Command::BusMute { bus: Bus::Engine, mute: true })));
}

#[test]
fn every_authored_segment_has_a_track_id() {
    let lib = Library::authored();
    let files = game::audio::library::authored_files();
    for s in &lib.songs {
        for seg in 0..s.segments {
            assert!(lib.track_id(&s.id, seg).is_some());
        }
        assert_eq!(lib.track_id(&s.id, s.segments), None);
    }
    let mut ids: Vec<u16> = files.iter().map(|f| f.0).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), files.len());
}

#[test]
fn a_segments_same_song_ids_are_the_songs_other_segments_next_first() {
    let lib = Library::authored();
    for s in &lib.songs {
        for seg in 0..s.segments {
            let others: Vec<u16> = (1..s.segments).map(|k| lib.track_id(&s.id, (seg + k) % s.segments).unwrap()).collect();
            let id = lib.track_id(&s.id, seg).unwrap();
            assert_eq!(game::audio::library::same_song_ids(id).collect::<Vec<_>>(), others);
        }
    }
}

#[test]
fn engine_cues_fire_once_and_their_flags_are_consumed() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig::default());
    e.bov_event = true;
    let (frame, cues) = local_frame(&mut e, &cfg, 0.0, Some(0.0));
    assert!(!frame.silent);
    assert_eq!(cues, [Cue::BlowOff]);
    assert!(!e.bov_event);
    assert!(local_frame(&mut e, &cfg, 0.0, Some(0.0)).1.is_empty());
    e.nitrous_event = true;
    assert_eq!(local_frame(&mut e, &cfg, 0.0, Some(0.0)).1, [Cue::NitrousTrigger]);
    assert!(!local_frame(&mut e, &cfg, 0.0, Some(0.0)).1.contains(&Cue::NitrousTrigger));
}

#[test]
fn nitrous_cues_fire_once_when_several_frames_are_drawn_between_ticks() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 0.15, ..EngineConfig::default() });
    e.nitrous_active = true;
    let mut heard = Vec::new();
    for _ in 0..3 {
        e.omega = e.idle_omega() + 10.0;
        e.step(0.1, 1.0, 0.0, false);
        heard.push((0..3).flat_map(|_| local_frame(&mut e, &cfg, 0.0, Some(0.0)).1).collect::<Vec<_>>());
    }
    assert_eq!(heard, [vec![Cue::NitrousTrigger], vec![Cue::NitrousEmpty], vec![]]);
}

#[test]
fn a_killed_or_distant_engine_is_silent() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig::default());
    assert!(local_frame(&mut e, &cfg, 0.0, Some(1.0e12)).0.silent);
    e.killed = true;
    assert!(local_frame(&mut e, &cfg, 0.0, None).0.silent);
}

#[test]
fn a_nitrous_press_made_while_silent_is_not_fired_when_the_engine_is_heard() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 2.0, ..EngineConfig::default() });
    e.nitrous_delivering = true;
    e.nitrous_event = true;
    assert!(local_frame(&mut e, &cfg, 0.0, Some(1.0e12)).1.is_empty());
    assert!(local_frame(&mut e, &cfg, 0.0, Some(0.0)).1.is_empty());
}

#[test]
fn the_synth_config_builds_from_the_game_config() {
    let c = game::audio::engine_feed::synth_config(&Config::defaults());
    assert!(!c.firing_phases().is_empty());
}

fn game_with_car() -> Option<game::Game> {
    let template = physics::testing::template();
    let setup = synthetic_setup(&baseline_car(), &template);
    let mut gw = GameWorld::new();
    gw.add_static(&Shape::boxed([500.0, 1.0, 500.0]), [0.0, -1.0, 0.0], 1, 1);
    let car = Car::spawn(&mut gw, &setup, [0.0, 0.8, 0.0], [0.0, 0.0, 0.0, 1.0], 1);
    Some(game::Game::new(gw, car))
}

#[test]
fn the_game_publishes_its_engine_for_the_audio_thread() {
    let Some(mut g) = game_with_car() else { return };
    g.tick(&Default::default());
    g.update_engine_audio(Some([0.0, 2.0, 0.0]));
    let f = g.audio.take_engine_frame().unwrap();
    assert!(f.inputs.rpm > 0.0);
    assert!(g.audio.take_engine_frame().is_none());
}

#[test]
fn the_title_changes_on_the_new_songs_first_beat_not_its_lead_in() {
    let songs = ["a", "b"].map(|id| Song { id: id.into(), bpm: 120.0, segments: 4, title: id.into() }).to_vec();
    let lib = Library { songs, menu_pool: vec![], rally_pool: vec![] };
    let mut d = MusicDirector::new(lib, make_stream(1, "music", 0), 100.0, 1.0);
    d.play_song("a");
    d.play_song("b");
    let first_beat = d.next_handoff;
    let ctx = Context::default();
    d.tick(first_beat - 1.0, ctx);
    assert_eq!((d.current_song.as_str(), d.song_title()), ("b", Some("a")));
    d.tick(first_beat, ctx);
    assert_eq!(d.song_title(), Some("b"));
}

#[test]
fn a_remote_car_is_loud_near_any_screen_camera_and_silent_when_far_or_stopped() {
    let cfg = Config::defaults();
    let pose = Pose { rpm: 3000.0, throttle: 0.8, speed: 12.0, ..Default::default() };
    let near = remote_frame(&pose, &cfg, &[[0.0, 0.0, 2.0]]);
    assert!(!near.silent && near.volume_db == 0.0);
    assert_eq!((near.inputs.rpm, near.inputs.throttle, near.inputs.wheel_speed), (3000.0, 0.8f32 as f64, 12.0));
    assert!(!near.inputs.nitrous_on);
    assert!(remote_frame(&Pose { nitrous: true, ..pose.clone() }, &cfg, &[[0.0, 0.0, 2.0]]).inputs.nitrous_on, "a peer's nitrous hisses as well as flames");
    let near_one_of_two = remote_frame(&pose, &cfg, &[[0.0, 0.0, 1.0e4], [0.0, 0.0, 1.0]]);
    assert!(!near_one_of_two.silent && near_one_of_two.volume_db == 0.0, "audible when any screen's camera is close");
    let mid = remote_frame(&pose, &cfg, &[[0.0, 0.0, 20.0]]);
    assert!(mid.volume_db < 0.0 && mid.volume_db > cfg.f64("engine_audio_max_attenuation_db"));
    let far = remote_frame(&pose, &cfg, &[[0.0, 0.0, 1.0e5]]);
    assert!(far.silent);
    let stopped = remote_frame(&Pose { rpm: 0.0, ..pose.clone() }, &cfg, &[[0.0; 3]]);
    assert!(stopped.silent);
}

#[test]
fn a_car_model_gives_its_catalogue_engine_for_remote_audio() {
    let Some(g) = game_with_car() else { return };
    let Some(spec) = g.catalogue.cars.first() else { return };
    let Some(id) = spec.get("id").and_then(|v| v.as_str()) else { return };
    let cfg = g.engine_config_for_model(&format!("{id}+aero")).expect("catalogue car");
    let sc = game::audio::engine_feed::synth_config(&cfg);
    assert!(!sc.firing_phases().is_empty() && sc.engine_cylinders > 0);
    assert!(g.engine_config_for_model("no such car").is_none());
}

fn shots(a: &mut Audio) -> Vec<Shot> {
    a.take_commands().into_iter().filter_map(|c| match c {
        Command::Shot(s) => Some(s),
        _ => None,
    }).collect()
}

fn a_sound_id() -> String {
    let rows = config::Catalogue::authored().sounds;
    let shot = rows.iter().find(|r| r.get("gain").is_some()).unwrap();
    shot.get("id").and_then(config::Value::as_str).unwrap().to_string()
}

fn row(json: serde_json::Value) -> config::Value {
    config::Value::from_json(&json)
}

#[test]
fn a_sound_row_becomes_a_shot_under_its_id() {
    let got = sounds::read(&[row(serde_json::json!({"id": "tap", "gain": 0.5, "parts": [{"tone_hz": 440, "tone_amp": 1.0}]}))]).unwrap();
    let [(id, Sound::Shot(shot))] = &got[..] else { panic!("one shot") };
    assert_eq!((id.as_str(), shot.gain, shot.parts[0].tone_hz), ("tap", 0.5, 440.0));
}

#[test]
fn a_sound_row_with_an_amp_becomes_a_layer_that_needs_no_gain() {
    let got = sounds::read(&[row(serde_json::json!({"id": "hum", "amp": 0.5, "hz": 300, "q": 0.7}))]).unwrap();
    let [(id, Sound::Layer(layer))] = &got[..] else { panic!("one layer") };
    assert_eq!((id.as_str(), layer.amp, layer.hz, layer.q), ("hum", 0.5, 300.0, 0.7));
}

#[test]
fn a_layer_row_missing_what_it_needs_or_mixed_with_a_shot_is_refused_by_name() {
    for bad in [
        serde_json::json!({"id": "hum", "amp": 0.5, "hz": 300}),
        serde_json::json!({"id": "hum", "amp": 0.5, "q": 0.7}),
        serde_json::json!({"id": "hum", "amp": -0.5, "hz": 300, "q": 0.7}),
        serde_json::json!({"id": "hum", "hz": 300, "q": 0.7}),
        serde_json::json!({"id": "hum", "amp": 0.5, "hz": 300, "q": 0.7, "gain": 1.0}),
    ] {
        assert!(sounds::read(&[row(bad.clone())]).is_err_and(|e| e.contains("hum")), "{bad}");
    }
}

#[test]
fn a_layer_is_not_found_as_a_shot_nor_a_shot_as_a_layer() {
    for (id, sound) in sounds::read(&config::Catalogue::authored().sounds).unwrap() {
        let as_shot = matches!(sound, Sound::Shot(_));
        assert_eq!((sounds::shot(&id).is_some(), sounds::layer(&id).is_some()), (as_shot, !as_shot), "{id}");
    }
}

#[test]
fn a_sound_row_that_could_never_be_heard_or_found_is_refused() {
    let part = serde_json::json!([{"tone_hz": 440, "tone_amp": 1.0, "length_s": 0.1}]);
    let no_gain = sounds::read(&[row(serde_json::json!({"id": "tap", "parts": part}))]);
    assert!(no_gain.unwrap_err().contains("tap"));
    assert!(sounds::read(&[row(serde_json::json!({"gain": 1.0, "parts": part}))]).is_err());
}

#[test]
fn a_misspelt_field_in_a_sound_row_is_refused_by_name() {
    for bad in [
        serde_json::json!({"id": "tap", "gain": 0.5, "varry": 0.1, "parts": [{"tone_hz": 440}]}),
        serde_json::json!({"id": "tap", "gain": 0.5, "parts": [{"tone_hz": 440, "varry": 1.0}]}),
        serde_json::json!({"id": "hum", "amp": 0.5, "hz": 300, "q": 0.7, "varry": 15}),
    ] {
        assert!(sounds::read(&[row(bad.clone())]).is_err_and(|e| e.contains("varry")), "{bad}");
    }
    let text = serde_json::json!({"id": "hum", "amp": 0.5, "hz": 300, "q": "0.7"});
    assert!(sounds::read(&[row(text)]).is_err(), "text where a number belongs");
}

#[test]
fn the_authored_sounds_can_all_be_loaded() {
    sounds::read(&config::Catalogue::authored().sounds).unwrap();
}

#[test]
fn a_played_sound_is_queued_at_the_asked_level_and_side() {
    let id = a_sound_id();
    let mut a = audio(false);
    a.take_commands();
    assert!(a.play(&id, 0.0, 0.0));
    assert!(a.play(&id, -20.0, -1.0));
    let got = shots(&mut a);
    assert_eq!(got.len(), 2);
    assert!((got[1].gain / got[0].gain - 0.1).abs() < 1e-6);
    assert_eq!(got[1].pan, -1.0);
}

#[test]
fn unknown_headless_and_switched_off_sounds_play_nothing() {
    let id = a_sound_id();
    let mut cfg = Config::defaults();
    cfg.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    for (mut a, id) in [(audio(false), "no such sound"), (audio(true), id.as_str()), (Audio::new(&cfg, 1, false, false), id.as_str())] {
        a.take_commands();
        assert!(!a.play(id, 0.0, 0.0));
        assert!(!a.play_shared(id));
        assert!(shots(&mut a).is_empty());
    }
}

#[test]
fn a_sound_meant_for_everyone_is_queued_by_the_host_and_not_a_split_screen_seat() {
    let id = a_sound_id();
    let mut a = audio(false);
    a.take_commands();
    assert!(a.play_shared(&id));
    assert_eq!(shots(&mut a).len(), 1);
    a.seat = true;
    assert!(!a.play_shared(&id));
    assert!(shots(&mut a).is_empty());
    assert!(a.play(&id, 0.0, 0.0), "a seat's own sounds still play");
}

#[test]
fn the_effects_volume_moves_only_the_sfx_bus() {
    let mut a = audio(false);
    a.take_commands();
    let before = [Bus::Master, Bus::Music, Bus::Engine].map(|b| a.buses.db(b));
    assert_eq!(a.set_effects_volume(2.0), 1.0);
    assert!(a.buses.db(Bus::Sfx).unwrap().abs() < 1e-9);
    assert_eq!(a.set_effects_volume(0.0), 0.0);
    assert!(a.buses.db(Bus::Sfx).unwrap() < -60.0);
    assert_eq!(before, [Bus::Master, Bus::Music, Bus::Engine].map(|b| a.buses.db(b)));
    let cmds = a.take_commands();
    assert!(!cmds.is_empty() && cmds.iter().all(|c| matches!(c, Command::BusDb { bus: synth::mix::Bus::Sfx, .. })));
}

fn engine_muted(a: &mut Audio, loading: bool) -> bool {
    a.take_commands();
    a.update(0.0, game::audio::Context { loading, ..Default::default() });
    a.take_commands().iter().any(|c| matches!(c, Command::BusMute { bus: synth::mix::Bus::Engine, mute: true }))
}

#[test]
fn the_engine_volume_moves_only_the_engine_bus_and_full_leaves_it_as_it_was() {
    let mut a = audio(false);
    a.take_commands();
    let before = [Bus::Master, Bus::Music, Bus::Sfx].map(|b| a.buses.db(b));
    assert_eq!(a.set_engine_volume(2.0), 1.0);
    assert!(a.buses.db(Bus::Engine).unwrap().abs() < 1e-9);
    assert!(a.set_engine_volume(0.5) == 0.5 && a.buses.db(Bus::Engine).unwrap() < 0.0);
    assert_eq!(before, [Bus::Master, Bus::Music, Bus::Sfx].map(|b| a.buses.db(b)));
    let cmds = a.take_commands();
    assert!(!cmds.is_empty() && cmds.iter().all(|c| matches!(c, Command::BusDb { bus: synth::mix::Bus::Engine, .. })));
}

#[test]
fn a_zero_engine_volume_mutes_the_engine_and_loading_still_does() {
    let mut a = audio(false);
    assert!(!engine_muted(&mut a, false));
    assert!(engine_muted(&mut a, true));
    a.set_engine_volume(0.0);
    assert!(engine_muted(&mut a, false));
    a.set_engine_volume(0.2);
    assert!(!engine_muted(&mut a, false));
    assert!(engine_muted(&mut a, true));
}

fn countdown(full_s: f64) -> Vec<(f64, &'static str)> {
    let (mut left, dt) = (full_s, 1.0 / 60.0);
    let mut heard = Vec::new();
    for _ in 0..600 {
        let before = left;
        left -= dt;
        if let Some(id) = sounds::countdown_sound(before, left, full_s) {
            heard.push((before, id));
        }
    }
    heard
}

#[test]
fn the_countdown_beeps_once_a_second_from_its_first_moment_then_says_go_once() {
    for full in [3.0, 2.5, 1.0] {
        let heard = countdown(full);
        let ids: Vec<&str> = heard.iter().map(|h| h.1).collect();
        let beeps = full.ceil() as usize;
        assert_eq!(ids, [vec!["countdown"; beeps], vec!["go"]].concat(), "{full}");
        assert_eq!(heard[0].0, full);
        assert!(heard[1..beeps].iter().all(|h| (h.0 - h.0.round()).abs() < 0.02), "{heard:?}");
    }
}
