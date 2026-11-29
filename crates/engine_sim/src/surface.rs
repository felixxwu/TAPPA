//! What is under a wheel: the terrain query the tyre model asks, and the grip numbers it resolves to.

use crate::drivetrain::DrivetrainConfig;
use crate::tire::{surface_blend, surface_mult};
use gdcompat::Vec3;

/// Terrain that answers `(road_weight, tarmac_weight)` at a world position; flat fixtures pass no terrain at all.
pub trait Surface {
    fn surface_at(&self, x: f64, z: f64) -> [f32; 2];
}

impl Surface for level::Bake {
    fn surface_at(&self, x: f64, z: f64) -> [f32; 2] {
        level::Bake::surface_at(self, x, z)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceParams {
    pub mu_mult: f64,
    pub slip_peak: f64,
    pub slide_ratio: f64,
    pub road_weight: f64,
}

/// `Drivetrain.surface_tire_params`: μ multiplier, optimum slip and sliding plateau at a contact, from one terrain query.
pub fn surface_tire_params(cfg: &DrivetrainConfig, weather_mu: f64, surface: Option<&dyn Surface>, cp: Vec3) -> SurfaceParams {
    let snowy = cfg.deep_snow_depth_m > 0.0;
    let Some(terrain) = surface else {
        return SurfaceParams {
            mu_mult: weather_mu * surface_mult(cfg.tire_snow_grip_mult, cfg.tire_tarmac_grip_mult, 0.0, snowy),
            slip_peak: cfg.tire_slip_peak,
            slide_ratio: cfg.sliding_grip_ratio,
            road_weight: 1.0,
        };
    };
    let s = terrain.surface_at(cp.x as f64, cp.z as f64);
    let tarmac = s[0] as f64 * s[1] as f64;
    SurfaceParams {
        mu_mult: surface_blend(cfg.grass_grip, cfg.gravel_grip, cfg.tarmac_grip, s)
            * weather_mu
            * surface_mult(cfg.tire_snow_grip_mult, cfg.tire_tarmac_grip_mult, tarmac, snowy),
        slip_peak: surface_blend(cfg.grass_slip_peak, cfg.gravel_slip_peak, cfg.tarmac_slip_peak, s),
        slide_ratio: surface_blend(cfg.grass_slide_ratio, cfg.gravel_slide_ratio, cfg.tarmac_slide_ratio, s),
        road_weight: s[0] as f64,
    }
}
