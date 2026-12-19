//! Music director logic, beeps and the `audio` trace row, all on synthetic songs.

use config::Config;
use engine_sim::config::EngineConfig;
use engine_sim::engine::Engine;
use game::audio::buses::{self, Bus};
use game::audio::engine_feed::{remote_frame, EngineAudio};
use game::world_systems::run::lobby::Pose;
use game::audio::library::{Library, Song};
use game::audio::music_director::{Context, Fire, MusicAction, MusicDirector};
use game::audio::{schedule, Audio};
use gdcompat::streams::make_stream;
use physics::testing::{baseline_car, synthetic_setup};
use physics::car::Car;
use physics::world::GameWorld;
use physics::Shape;
use serde_json::json;
use synth::mix::{Command, Cue};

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
fn a_beep_is_logged_with_its_raw_arguments_and_taken_once() {
    let mut a = audio(true);
    assert!(!a.play_beep(0.0, 0.0, 0.0));
    a.play_beep(1200.0, 0.25, 3.0);
    assert_eq!(a.take_beeps(), [json!({"hz": 0.0, "sec": 0.0, "db": 0.0}), json!({"hz": 1200.0, "sec": 0.25, "db": 3.0})]);
    assert!(a.take_beeps().is_empty());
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
fn a_disabled_sfx_config_makes_no_sound_but_still_logs() {
    let mut cfg = Config::defaults();
    cfg.set("sfx_enabled", config::Value::Bool(false)).unwrap();
    let mut a = Audio::new(&cfg, 1, false, false);
    assert!(a.beep_spec(0.0, 0.0, 0.0).is_none());
    assert!(!a.play_beep(0.0, 0.0, 0.0));
    assert_eq!(a.take_beeps().len(), 1);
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
fn engine_cues_fire_once_and_the_bov_flag_is_consumed() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig::default());
    let mut ea = EngineAudio::default();
    e.bov_event = true;
    let (frame, cues) = ea.frame(&mut e, &cfg, 0.0, Some(0.0));
    assert!(!frame.silent);
    assert_eq!(cues, [Cue::BlowOff]);
    assert!(!e.bov_event);
    assert!(ea.frame(&mut e, &cfg, 0.0, Some(0.0)).1.is_empty());
    e.nitrous_delivering = true;
    assert_eq!(ea.frame(&mut e, &cfg, 0.0, Some(0.0)).1, [Cue::NitrousTrigger]);
    assert!(!ea.frame(&mut e, &cfg, 0.0, Some(0.0)).1.contains(&Cue::NitrousTrigger));
}

#[test]
fn a_killed_or_distant_engine_is_silent() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig::default());
    let mut ea = EngineAudio::default();
    assert!(ea.frame(&mut e, &cfg, 0.0, Some(1.0e12)).0.silent);
    e.killed = true;
    assert!(ea.frame(&mut e, &cfg, 0.0, None).0.silent);
}

#[test]
fn a_nitrous_press_made_while_silent_is_not_fired_when_the_engine_is_heard() {
    let cfg = Config::defaults();
    let mut e = Engine::new(EngineConfig { nitrous_boost_gain: 0.3, nitrous_tank_seconds: 2.0, ..EngineConfig::default() });
    let mut ea = EngineAudio::default();
    e.nitrous_delivering = true;
    assert!(ea.frame(&mut e, &cfg, 0.0, Some(1.0e12)).1.is_empty());
    assert!(ea.frame(&mut e, &cfg, 0.0, Some(0.0)).1.is_empty());
}

#[test]
fn the_synth_config_builds_from_the_game_config() {
    let c = game::audio::engine_feed::synth_config(&Config::defaults());
    assert!(!c.firing_phases().is_empty());
}

#[test]
fn the_engine_gets_a_new_voice_when_its_engine_changes_and_only_then() {
    let mut cfg = Config::defaults();
    let mut ea = EngineAudio::default();
    assert!(ea.new_voice(&cfg).is_some(), "the first voice");
    assert!(ea.new_voice(&cfg).is_none());
    let cylinders = cfg.i64("engine_cylinders") + 1;
    cfg.set_num("engine_cylinders", cylinders as f64).unwrap();
    assert_eq!(ea.new_voice(&cfg).map(|v| v.engine_cylinders), Some(cylinders));
    assert!(ea.new_voice(&cfg).is_none());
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
fn a_beep_made_during_a_tick_is_a_beep_event_at_the_next_tick() {
    let Some(mut g) = game_with_car() else { return };
    g.tick(&Default::default());
    g.audio.play_beep(880.0, 0.12, 0.0);
    g.tick(&Default::default());
    let beeps: Vec<_> = g.events.iter().filter(|e| e.kind == "beep").collect();
    assert_eq!(beeps.len(), 1);
    assert_eq!(beeps[0].tick, 1);
    g.tick(&Default::default());
    assert_eq!(g.events.iter().filter(|e| e.kind == "beep").count(), 1);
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
