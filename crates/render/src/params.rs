//! The table of numbers the level shaders read (`Materials` binding 0): what each vec4 holds, filled with the game's defaults.

pub const TIME: (usize, usize) = (3, 3);
pub const TREE_TINTS: usize = 9;
pub const MAX_TREE_KINDS: usize = crate::material::PARAM_VEC4S - TREE_TINTS;

pub struct Look {
    pub frame_size_m: f32,
    pub frame_n: f32,
    pub tree_draw_m: f32,
    pub tree_fade_m: f32,
    pub fog_end_m: f32,
    pub fog_curve: f32,
    pub trees: Vec<([f32; 3], f32)>,
}

pub fn table(look: &Look) -> Vec<[f32; 4]> {
    let c = config::Config::defaults();
    let f = |k: &str| c.f64(k) as f32;
    let mut t = vec![
        [look.frame_size_m, look.frame_n, 0.0, 0.0],
        [f("ground_cover_fade_start"), f("ground_cover_fade_end"), f("ground_cover_far_fade_start"), f("ground_cover_far_fade_end")],
        [f("level_ao_bush_base"), f("level_ao_bush_base_height_m"), look.tree_draw_m, look.tree_fade_m],
        [0.6, 0.6, 0.35, 0.0],
        [f("level_ao_tree_base"), f("level_ao_tree_base_height"), 0.0, 0.0],
        [1.0, 0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0, 0.0],
        [0.58, 0.62, 0.64, look.fog_end_m],
        [look.fog_curve, 1.0, f("level_ao_tree_ground"), 0.0],
    ];
    for (tint, scale) in look.trees.iter().take(MAX_TREE_KINDS) {
        t.push([tint[0], tint[1], tint[2], *scale]);
    }
    t
}

pub fn set_weather(table: &mut [[f32; 4]], fog: [f32; 3], fog_end: f32, light: f32, sway: f32, c: &config::Config) {
    let (sin, cos) = (c.f64("foliage_wind_dir_deg") as f32).to_radians().sin_cos();
    (table[0][2], table[0][3]) = (c.f64("snow_visual_depth_m") as f32, c.f64("level_snow_road_lighten") as f32);
    (table[4][2], table[4][3]) = (sway, c.f64("foliage_wind_speed") as f32);
    table[5] = [cos, 0.0, sin, c.f64("ice_noise_cutoff") as f32];
    table[8][3] = c.f64("ice_noise_freq_per_m") as f32;
    table[6] = [light, light, light, 0.0];
    table[7] = [fog[0], fog[1], fog[2], fog_end];
}

pub fn set_time(table: &mut [[f32; 4]], seconds: f32) {
    table[TIME.0][TIME.1] = seconds;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_fits_the_uniform_and_carries_the_clock() {
        let mut t = table(&Look { frame_size_m: 600.0, frame_n: 601.0, tree_draw_m: 1500.0, tree_fade_m: 60.0, fog_end_m: 1500.0, fog_curve: 1.5, trees: vec![] });
        assert!(t.len() <= crate::material::PARAM_VEC4S);
        set_time(&mut t, 2.5);
        assert_eq!(t[3][3], 2.5);
    }

    #[test]
    fn fog_is_depth_fog_at_full_density() {
        let t = table(&Look { frame_size_m: 600.0, frame_n: 601.0, tree_draw_m: 1500.0, tree_fade_m: 60.0, fog_end_m: 1500.0, fog_curve: 1.5, trees: vec![] });
        assert_eq!((t[8][0], t[8][1]), (1.5, 1.0));
    }
}
