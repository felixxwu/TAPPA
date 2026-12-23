//! The road rumble sent to the wheel: how strong and how fast it shakes from surface, slip, speed and ABS.

use config::Config;

#[derive(Clone, Copy, Debug)]
pub struct RumbleParams {
    pub max: f64,
    pub hz: f64,
    pub speed_full_ms: f64,
    pub rolling: f64,
    pub offroad: f64,
    pub abs_hz: f64,
    pub abs_amp: f64,
}

impl RumbleParams {
    pub fn from_config(c: &Config) -> RumbleParams {
        RumbleParams {
            max: c.f64("ffb_rumble_max"),
            hz: c.f64("ffb_rumble_hz"),
            speed_full_ms: c.f64("ffb_rumble_speed_full_ms"),
            rolling: c.f64("ffb_rumble_rolling"),
            offroad: c.f64("ffb_rumble_offroad"),
            abs_hz: c.f64("ffb_rumble_abs_hz"),
            abs_amp: c.f64("ffb_rumble_abs_amp"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RumbleIn {
    pub live: bool,
    pub in_contact: bool,
    pub speed_ms: f64,
    pub road_weight: f64,
    pub tarmac_weight: f64,
    pub lat_used: f64,
    pub abs_active: bool,
    pub strength: f64,
    pub fade: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RumbleOut {
    pub amp: f32,
    pub hz: f32,
}

pub fn looseness(road_weight: f64, tarmac_weight: f64, offroad: f64) -> f64 {
    let road = road_weight.clamp(0.0, 1.0);
    let gravel = road - tarmac_weight.clamp(0.0, road);
    (gravel + (1.0 - road) * offroad).clamp(0.0, 1.0)
}

pub fn rumble(p: &RumbleParams, i: &RumbleIn) -> RumbleOut {
    if !i.live || !i.in_contact || i.strength <= 0.0 || p.max <= 0.0 {
        return RumbleOut::default();
    }
    let scale = p.max * i.strength.clamp(0.0, 1.0) * i.fade.clamp(0.0, 1.0);
    if i.abs_active {
        return RumbleOut { amp: (p.abs_amp * scale) as f32, hz: p.abs_hz as f32 };
    }
    let speed_gain = if p.speed_full_ms > 0.0 { (i.speed_ms / p.speed_full_ms).clamp(0.0, 1.0) } else { 1.0 };
    let slip = i.lat_used.clamp(0.0, 1.0);
    let amp = looseness(i.road_weight, i.tarmac_weight, p.offroad) * speed_gain * (p.rolling + (1.0 - p.rolling) * slip) * scale;
    RumbleOut { amp: amp as f32, hz: p.hz as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> RumbleParams {
        RumbleParams { max: 0.5, hz: 12.0, speed_full_ms: 20.0, rolling: 0.3, offroad: 0.6, abs_hz: 15.0, abs_amp: 0.4 }
    }

    fn gravel(speed_ms: f64) -> RumbleIn {
        RumbleIn { live: true, in_contact: true, speed_ms, road_weight: 1.0, tarmac_weight: 0.0, lat_used: 0.0, abs_active: false, strength: 1.0, fade: 1.0 }
    }

    #[test]
    fn tarmac_has_no_rumble_and_loose_ground_has_some() {
        let tarmac = RumbleIn { tarmac_weight: 1.0, ..gravel(20.0) };
        assert_eq!(rumble(&params(), &tarmac).amp, 0.0);
        assert!(rumble(&params(), &gravel(20.0)).amp > 0.0);
    }

    #[test]
    fn rolling_straight_on_gravel_has_a_baseline_that_slip_raises_to_the_full_level() {
        let p = params();
        let straight = rumble(&p, &gravel(20.0)).amp;
        let sliding = rumble(&p, &RumbleIn { lat_used: 1.0, ..gravel(20.0) }).amp;
        let beyond = rumble(&p, &RumbleIn { lat_used: 3.0, ..gravel(20.0) }).amp;
        assert!(straight > 0.0 && sliding > straight);
        assert_eq!(beyond, sliding, "it stops growing past the slip peak");
    }

    #[test]
    fn speed_changes_the_rumbles_strength_but_never_its_frequency() {
        let p = params();
        let (slow, fast) = (rumble(&p, &gravel(5.0)), rumble(&p, &gravel(20.0)));
        assert!(fast.amp > slow.amp);
        assert_eq!(slow.hz, fast.hz);
        assert!(fast.hz > 0.0 && fast.hz < 40.0, "a low rumble, not a buzz");
    }

    #[test]
    fn abs_replaces_the_surface_rumble_with_its_own_pulse_even_on_tarmac() {
        let p = params();
        let on_tarmac = RumbleIn { tarmac_weight: 1.0, abs_active: true, ..gravel(20.0) };
        let out = rumble(&p, &on_tarmac);
        assert_eq!(out.hz, p.abs_hz as f32);
        assert!(out.amp > 0.0);
    }

    #[test]
    fn it_is_silent_when_not_live_off_the_ground_or_switched_off() {
        let p = params();
        for i in [RumbleIn { live: false, ..gravel(20.0) }, RumbleIn { in_contact: false, ..gravel(20.0) }, RumbleIn { strength: 0.0, ..gravel(20.0) }, RumbleIn { fade: 0.0, ..gravel(20.0) }] {
            assert_eq!(rumble(&p, &i).amp, 0.0);
        }
    }

    #[test]
    fn the_edge_of_a_tarmac_road_rumbles_only_for_its_grass_half() {
        assert_eq!(looseness(0.5, 0.5, 0.6), 0.3);
    }

    #[test]
    fn grass_rumbles_less_than_gravel() {
        let p = params();
        let grass = RumbleIn { road_weight: 0.0, ..gravel(20.0) };
        assert!(rumble(&p, &grass).amp < rumble(&p, &gravel(20.0)).amp);
        assert!(rumble(&p, &grass).amp > 0.0);
    }

    #[test]
    fn the_strength_slider_scales_the_rumble_and_the_cap_bounds_it() {
        let p = params();
        let full = rumble(&p, &RumbleIn { lat_used: 1.0, ..gravel(40.0) }).amp;
        let half = rumble(&p, &RumbleIn { lat_used: 1.0, strength: 0.5, ..gravel(40.0) }).amp;
        assert!((half - full / 2.0).abs() < 1e-6);
        assert!(full <= p.max as f32);
    }
}
