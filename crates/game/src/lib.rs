//! The game: tick, events, profile and actions (Phase 5 WP6). `Game` owns the simulated state and `Game::tick` advances it one physics step.

pub mod camera;
pub mod crowd;
pub mod events;
pub mod input;
pub mod replay;
pub mod streamer;
pub mod trace;
pub mod trees;
pub mod log_piles;
pub mod world;

mod tick;

pub use events::GameEvent;
pub use tick::{TickInput, ACTIONS};

use engine_sim::surface::Surface;
use physics::bushes::Bushes;
use physics::car::Car;
use physics::static_world::Trees;
use physics::world::GodotWorld;

/// Everything one run of the game holds. Systems that are not ported yet are absent, not stubbed with fake state.
pub struct Game {
    pub world: GodotWorld,
    pub car: Car,
    pub surface: Option<Box<dyn Surface>>,
    pub trees: Option<Trees>,
    pub bushes: Option<Bushes>,
    pub tick_no: i64,
    pub paused: bool,
    pub events: Vec<GameEvent>,
    pub replay: Option<replay::Recording>,
    pub pose_feed: bool,
    pub trace_state: trace::TraceState,
    prev: Option<serde_json::Value>,
}

impl Game {
    pub fn new(world: GodotWorld, car: Car) -> Game {
        Game { world, car, surface: None, trees: None, bushes: None, tick_no: 0, paused: false, events: Vec::new(), replay: None, pose_feed: false, trace_state: Default::default(), prev: None }
    }
}
