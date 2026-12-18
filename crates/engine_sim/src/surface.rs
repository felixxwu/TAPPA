//! What is under a wheel: the terrain query the tyre model asks, and the grip numbers it resolves to.

use crate::drivetrain::DrivetrainConfig;
use crate::tire::{surface_blend, surface_mult};
use gdcompat::{lerpf, Vec3};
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
    pub ice_weight: f64,
}

pub fn ice_weight(snowy: bool, road: f32, x: f64, z: f64, freq_per_m: f64, cutoff: f64) -> f64 {
    if snowy { (level::ice_at(x, z, freq_per_m, cutoff) * road) as f64 } else { 0.0 }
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
            ice_weight: 0.0,
        };
    };
    let s = terrain.surface_at(cp.x as f64, cp.z as f64);
    let tarmac = s.road as f64 * s.tarmac as f64;
    let ice = ice_weight(snowy, s.road, cp.x as f64, cp.z as f64, cfg.ice_noise_freq_per_m, cfg.ice_noise_cutoff);
    let toward_ice = |base: f64, on_ice: f64| lerpf(base, on_ice, ice);
    SurfaceParams {
        mu_mult: toward_ice(surface_blend(cfg.grass_grip, cfg.gravel_grip, cfg.tarmac_grip, s)
            * weather_mu
            * surface_mult(cfg.tire_snow_grip_mult, cfg.tire_tarmac_grip_mult, tarmac, snowy),
            cfg.ice_grip * weather_mu * cfg.tire_snow_grip_mult),
        slip_peak: toward_ice(surface_blend(cfg.grass_slip_peak, cfg.gravel_slip_peak, cfg.tarmac_slip_peak, s), cfg.ice_slip_peak),
        slide_ratio: toward_ice(surface_blend(cfg.grass_slide_ratio, cfg.gravel_slide_ratio, cfg.tarmac_slide_ratio, s), cfg.ice_slide_ratio),
        fall_span: toward_ice(surface_blend(cfg.grass_fall_span, cfg.gravel_fall_span, cfg.tarmac_fall_span, s), cfg.ice_fall_span),
        road_weight: s.road as f64,
        tarmac_weight: tarmac,
        ice_weight: ice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_icy_point(road: f32) -> Option<f64> {
        (0..4000).map(|i| i as f64 * 0.5).find(|&x| ice_weight(true, road, x, 10.0, 0.05, 0.5) > 0.5)
    }

    #[test]
    fn ice_needs_snow() {
        let x = first_icy_point(1.0).unwrap();
        assert_eq!(ice_weight(false, 1.0, x, 10.0, 0.05, 0.5), 0.0);
    }

    #[test]
    fn ice_needs_road() {
        let x = first_icy_point(1.0).unwrap();
        assert_eq!(ice_weight(true, 0.0, x, 10.0, 0.05, 0.5), 0.0);
        assert!(ice_weight(true, 0.5, x, 10.0, 0.05, 0.5) < ice_weight(true, 1.0, x, 10.0, 0.05, 0.5));
    }
}
