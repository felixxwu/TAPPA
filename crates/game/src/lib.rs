//! The game: tick, events, profile and actions. `Game` owns the simulated state and `Game::tick` advances it one physics step.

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
pub use load::{LevelFiles, LevelState, SharedLevel, Spawn};
pub use profile::Profile;
pub use tick::{TickInput, ACTIONS};

use camera::{CameraManager, ChaseCamera};
use config::Config;
use engine_sim::surface::Surface;
use physics::bushes::Bushes;
use physics::car::Car;
use physics::static_world::{Fences, Trees};
use physics::world::GameWorld;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugOverlay {
    Off,
    Readouts,
    ReadoutsAndTiles,
}

impl DebugOverlay {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Readouts,
            Self::Readouts => Self::ReadoutsAndTiles,
            Self::ReadoutsAndTiles => Self::Off,
        }
    }
}

pub struct Game {
    pub world: GameWorld,
    pub car: Car,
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
    pub look_stick: f32,
    pub exhaust: Vec<[f32; 4]>,
    pub smoke_local: [f32; 3],
    pub car_swaps: u32,
    pub lamps: (Vec<[f32; 3]>, Vec<[f32; 3]>),
    pub config: Config,
    pub fitted: Config,
    pub body_layout: Option<(String, f64)>,
    pub authored: Config,
    pub catalogue: config::Catalogue,
    pub profile: Profile,
    pub audio: audio::Audio,
    pub script: Vec<serde_json::Value>,
    pub(crate) script_step: usize,
    pub tick_no: i64,
    pub paused: bool,
    pub menu_up: bool,
    pub debug_overlay: DebugOverlay,
    pub events: Vec<GameEvent>,
    pub replay: Option<replay::Recording>,
    pub pose_feed: bool,
    pub trace_state: trace::TraceState,
    pub systems: world_systems::WorldSystems,
    prev: Option<serde_json::Value>,
    pub stream_out: Option<Vec<streamer::Work>>,
    pub stream_done: Vec<(terrain::planner::JobId, terrain::Chunk)>,
    pub shared: Option<std::sync::Arc<SharedLevel>>,
}

impl Game {
    pub fn new(world: GameWorld, car: Car) -> Game {
        Game { world, car, wheel_driving: false, surface: None, trees: None, bushes: None, cover: Default::default(), fences: None, streamer: None, level: None, felled: Default::default(), spectators: None, chase: None, cameras: None, half_length: 0.0, half_width: 0.0, look_stick: 0.0, exhaust: Vec::new(), smoke_local: [0.0; 3], car_swaps: 0, lamps: Default::default(), config: Config::defaults(), fitted: Config::defaults(), body_layout: None, authored: Config::defaults(), catalogue: config::Catalogue::authored(), profile: Profile::default(), audio: audio::Audio::new(&Config::defaults(), 0, true, false), script: Vec::new(), script_step: 0, tick_no: 0, paused: false, menu_up: false, debug_overlay: DebugOverlay::Off, events: Vec::new(), replay: None, pose_feed: false, trace_state: Default::default(), systems: Default::default(), prev: None, stream_out: None, stream_done: Vec::new(), shared: None }
    }
}
