//! A felled tree: its crack when the car breaks it and its thud when it lands.

use super::noise::Noise;
use config::Config;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falling {
    pub size: f64,
    pub speed_ms: f64,
    pub at: [f32; 3],
    pub lands_in_s: f64,
}

#[derive(Default)]
pub struct Falls {
    falling: Vec<Falling>,
}

impl Falls {
    pub fn start(&mut self, tree: Falling, cfg: &Config) -> Noise {
        self.falling.push(tree);
        let force = tree.size * (tree.speed_ms / cfg.f64("sfx_tree_full_ms")).min(1.0);
        Noise { id: "tree_crack", gain_db: cfg.f64("sfx_tree_quietest_db") * (1.0 - force.sqrt()), pan: 0.0, at: None }
    }

    pub fn step(&mut self, dt_s: f64, cfg: &Config) -> Vec<Noise> {
        let mut landed = Vec::new();
        if dt_s > 0.0 {
            self.falling.retain_mut(|tree| {
                tree.lands_in_s -= dt_s;
                let down = tree.lands_in_s <= 0.0;
                if down {
                    landed.push(Noise { id: "tree_land", gain_db: cfg.f64("sfx_tree_quietest_db") * (1.0 - tree.size), pan: 0.0, at: Some(tree.at) });
                }
                !down
            });
        }
        landed
    }

    pub fn clear(&mut self) {
        self.falling.clear();
    }
}
