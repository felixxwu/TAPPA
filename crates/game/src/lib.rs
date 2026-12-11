//! The game: tick, events, profile and actions (Phase 5 WP6). `Game` owns the simulated state and `Game::tick` advances it one physics step.

pub mod adaptive;
pub mod audio;
pub mod camera;
pub mod car_visual;
pub mod cover;
pub mod debug_draw;
pub mod crowd;
pub mod events;
pub mod fitting;
pub mod flyover;
pub mod hud;
pub mod input;
pub mod replay;
pub mod stage_replay;
pub mod spectators;
pub mod streamer;
pub mod touch;
pub mod trace;
pub mod trees;
pub mod log_piles;
pub mod pages;
pub mod persist;
pub mod profile;
pub mod save;
pub mod cloud;
pub mod shell;
pub mod world;
pub mod world_systems;
pub mod yard;

mod load;
pub mod tick;

pub use events::GameEvent;
pub use load::{LevelFiles, LevelState, Spawn};
pub use profile::Profile;
pub use tick::{TickInput, ACTIONS};

use camera::{CameraManager, ChaseCamera};
use config::Config;
use engine_sim::surface::Surface;
use physics::bushes::Bushes;
use physics::car::Car;
use physics::static_world::{Fences, Trees};
use physics::world::GodotWorld;

/// Everything one run of the game holds. Systems that are not ported yet are absent, not stubbed with fake state.
pub struct Game {
    pub world: GodotWorld,
    pub car: Car,
    /// A calibrated racing wheel is driving: the car steers directly from the wheel angle.
    pub wheel_driving: bool,
    pub surface: Option<Box<dyn Surface>>,
    pub trees: Option<Trees>,
    pub bushes: Option<Bushes>,
    pub cover: cover::Cover,
    pub fences: Option<Fences>,
    pub streamer: Option<streamer::Streamer>,
    pub level: Option<LevelState>,
    pub felled: trees::Felled,
    pub spectators: Option<spectators::Spectators>,
    pub chase: Option<ChaseCamera>,
    pub cameras: Option<CameraManager>,
    pub half_length: f32,
    pub half_width: f32,
    /// Right-stick look this tick, -1..1 (positive swings the chase camera to the right); the app sets it before `tick`.
    pub look_stick: f32,
    pub exhaust: Vec<[f32; 4]>,
    pub smoke_local: [f32; 3],
    /// Counts `swap_car` calls and stage-replay jumps (`stage_replay`), so the renderer can drop the old tyre marks and particles.
    pub car_swaps: u32,
    pub lamps: (Vec<[f32; 3]>, Vec<[f32; 3]>),
    pub config: Config,
    /// `config` with the driven car, its engine and its fitted parts applied.
    pub fitted: Config,
    pub authored: Config,
    pub catalogue: config::Catalogue,
    pub profile: Profile,
    pub audio: audio::Audio,
    pub script: Vec<serde_json::Value>,
    pub(crate) script_step: usize,
    pub tick_no: i64,
    /// The world stands still: only the in-stage (or free roam) pause menu and photo mode freeze it. Set through `hold_for_menu`.
    pub paused: bool,
    /// A menu has the input: the car gets none, but the world keeps moving behind it.
    pub menu_up: bool,
    /// The H key's debug view: force arrows, collision hull and dev readouts over a body-less car.
    pub debug_overlay: bool,
    pub events: Vec<GameEvent>,
    pub replay: Option<replay::Recording>,
    pub pose_feed: bool,
    pub trace_state: trace::TraceState,
    pub systems: world_systems::WorldSystems,
    prev: Option<serde_json::Value>,
    /// With `Some`, ground builds queue here for the app to run on workers instead of running inline; it hands them back through `stream_done`.
    pub stream_out: Option<Vec<streamer::Work>>,
    pub stream_done: Vec<(terrain::planner::JobId, terrain::Chunk)>,
}

impl Game {
    pub fn new(world: GodotWorld, car: Car) -> Game {
        Game { world, car, wheel_driving: false, surface: None, trees: None, bushes: None, cover: Default::default(), fences: None, streamer: None, level: None, felled: Default::default(), spectators: None, chase: None, cameras: None, half_length: 0.0, half_width: 0.0, look_stick: 0.0, exhaust: Vec::new(), smoke_local: [0.0; 3], car_swaps: 0, lamps: Default::default(), config: Config::defaults(), fitted: Config::defaults(), authored: Config::defaults(), catalogue: config::Catalogue::authored(), profile: Profile::default(), audio: audio::Audio::new(&Config::defaults(), 0, true, false), script: Vec::new(), script_step: 0, tick_no: 0, paused: false, menu_up: false, debug_overlay: false, events: Vec::new(), replay: None, pose_feed: false, trace_state: Default::default(), systems: Default::default(), prev: None, stream_out: None, stream_done: Vec::new() }
    }
}
