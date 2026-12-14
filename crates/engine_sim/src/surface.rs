//! What is under a wheel: the terrain query the tyre model asks, and the grip numbers it resolves to.

use crate::drivetrain::DrivetrainConfig;
use crate::tire::{surface_blend, surface_mult};
use gdcompat::Vec3;
pub use level::SurfaceMix;

pub trait Surface {
    fn surface_at(&self, x: f64, z: f64) -> SurfaceMix;
}

impl Surface for level::Bake {
    fn surface_at(&self, x: f64, z: f64) -> SurfaceMix {
        level::Bake::surface_at(self, x, z)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceParams {
    pub mu_mult: f64,
    pub slip_peak: f64,
    pub slide_ratio: f64,
    pub fall_span: f64,
    pub road_weight: f64,
    pub tarmac_weight: f64,
}

pub fn surface_tire_params(cfg: &DrivetrainConfig, weather_mu: f64, surface: Option<&dyn Surface>, cp: Vec3) -> SurfaceParams {
    let snowy = cfg.deep_snow_depth_m > 0.0;
    let Some(terrain) = surface else {
        return SurfaceParams {
            mu_mult: weather_mu * surface_mult(cfg.tire_snow_grip_mult, cfg.tire_tarmac_grip_mult, 0.0, snowy),
            slip_peak: cfg.tire_slip_peak,
            slide_ratio: cfg.sliding_grip_ratio,
            fall_span: cfg.tire_fall_span,
            road_weight: 1.0,
            tarmac_weight: 1.0,
        };
    };
    let s = terrain.surface_at(cp.x as f64, cp.z as f64);
    let tarmac = s.road as f64 * s.tarmac as f64;
    SurfaceParams {
        mu_mult: surface_blend(cfg.grass_grip, cfg.gravel_grip, cfg.tarmac_grip, s)
            * weather_mu
            * surface_mult(cfg.tire_snow_grip_mult, cfg.tire_tarmac_grip_mult, tarmac, snowy),
        slip_peak: surface_blend(cfg.grass_slip_peak, cfg.gravel_slip_peak, cfg.tarmac_slip_peak, s),
        slide_ratio: surface_blend(cfg.grass_slide_ratio, cfg.gravel_slide_ratio, cfg.tarmac_slide_ratio, s),
        fall_span: surface_blend(cfg.grass_fall_span, cfg.gravel_fall_span, cfg.tarmac_fall_span, s),
        road_weight: s.road as f64,
        tarmac_weight: tarmac,
    }
}
