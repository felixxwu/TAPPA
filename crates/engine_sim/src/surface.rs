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

    struct Patch(SurfaceMix);

    impl Surface for Patch {
        fn surface_at(&self, _x: f64, _z: f64) -> SurfaceMix {
            self.0
        }
    }

    fn cfg(deep_snow_depth_m: f64) -> DrivetrainConfig {
        DrivetrainConfig {
            grass_grip: 0.5,
            gravel_grip: 0.7,
            tarmac_grip: 0.9,
            ice_grip: 0.2,
            tire_snow_grip_mult: 0.6,
            tire_tarmac_grip_mult: 1.5,
            ice_noise_freq_per_m: 0.05,
            ice_noise_cutoff: 1.0,
            deep_snow_depth_m,
            ..DrivetrainConfig::default()
        }
    }

    fn mu(cfg: &DrivetrainConfig, weather: f64, mix: Option<SurfaceMix>, x: f64) -> f64 {
        let patch = mix.map(Patch);
        surface_tire_params(cfg, weather, patch.as_ref().map(|p| p as &dyn Surface), Vec3::new(x as f32, 0.0, 10.0)).mu_mult
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} is not {b}");
    }

    #[test]
    fn grip_is_the_ground_times_the_weather_times_the_tyres_suit_for_it() {
        let road = |tarmac| Some(SurfaceMix { road: 1.0, tarmac });
        close(mu(&cfg(0.0), 0.8, road(1.0), 0.0), 0.9 * 0.8 * 1.5);
        close(mu(&cfg(0.0), 0.8, road(0.0), 0.0), 0.7 * 0.8);
        close(mu(&cfg(0.0), 0.8, Some(SurfaceMix::OFF_ROAD), 0.0), 0.5 * 0.8);
        close(mu(&cfg(0.1), 0.8, road(1.0), 0.0), 0.9 * 0.8 * 0.6);
    }

    #[test]
    fn ground_with_no_level_under_it_still_feels_the_weather_and_the_snow() {
        close(mu(&cfg(0.0), 0.8, None, 0.0), 0.8);
        close(mu(&cfg(0.1), 0.8, None, 0.0), 0.8 * 0.6);
    }

    #[test]
    fn a_patch_is_as_much_tarmac_as_its_road_and_its_paving_together() {
        let patch = Patch(SurfaceMix { road: 0.5, tarmac: 0.5 });
        close(surface_tire_params(&cfg(0.0), 1.0, Some(&patch), Vec3::ZERO).tarmac_weight, 0.25);
    }

    #[test]
    fn full_ice_replaces_the_grip_of_the_road_under_it() {
        let icy = DrivetrainConfig { ice_noise_cutoff: 0.5, ..cfg(0.1) };
        let x = (0..4000).map(|i| i as f64 * 0.5).find(|&x| ice_weight(true, 1.0, x, 10.0, 0.05, 0.5) == 1.0).unwrap();
        close(mu(&icy, 0.8, Some(SurfaceMix { road: 1.0, tarmac: 1.0 }), x), 0.2 * 0.8 * 0.6);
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
