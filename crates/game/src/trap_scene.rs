//! Where a stage's speed cameras, limit signs and road marks stand, and the one mesh they are all drawn as.

use crate::world_systems::run::{speed_traps::along, speed_traps::Course, stage::Stage, Phase, Run};
use crate::pages::finish::Flash;
use crate::Game;
use models::speed_trap::{gatso, limit_sign, road_ticks, Detail};
use models::Mesh;

pub const FLASH_KEY: &str = "speed_trap_flash";

const POST_CLEAR_M: f32 = 2.9;
const SIGN_RIGHT_OF_CAMERA_M: f64 = 1.2;
const FURTHER_M: [f32; 4] = [0.0, 1.0, 2.0, 4.0];
const EARLIER_SAMPLES: usize = 5;
const SEEN_FROM_M: f64 = 35.0;
const CROWN_SHARE: f32 = 0.35;
const TICKS_BEFORE_M: f64 = 20.0;
const TICKS_AFTER_M: f64 = 7.0;

const MOST_BELOW_ROAD_M: f64 = 0.2;
const FOOT_M: f64 = 0.01;
const TICKS_PER_S: f64 = 60.0;
const PHOTO_BEYOND_M: std::ops::Range<f32> = 6.5..25.0;
const PHOTO_HALF_HEIGHT_M: f32 = 2.2;

type V = [f32; 2];

#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    pub at: V,
    pub yaw: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub mph: u32,
    pub road: V,
    pub camera: Stand,
    pub marks: Vec<[f64; 2]>,
    pub width_m: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    pub next: usize,
    pub flash: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Photos {
    taken: Vec<bool>,
}

impl Photos {
    pub fn taken(&self) -> &[bool] {
        &self.taken
    }

    pub fn due(&mut self, course: Option<&Course>, car: V) -> Option<usize> {
        let traps = course.map_or(&[][..], |c| &c.traps[..]);
        self.taken.resize(traps.len().min(ui::PHOTOS[0] * ui::PHOTOS[1]), false);
        self.taken.iter_mut().zip(traps).for_each(|(taken, t)| *taken &= t.passed.is_some());
        let i = self.taken.iter().zip(traps).position(|(taken, t)| !taken && t.beaten() && PHOTO_BEYOND_M.contains(&t.beyond_m(car)))?;
        self.taken[i] = true;
        Some(i)
    }
}

pub fn photo_fov_deg(from_car_m: f32) -> f32 {
    (2.0 * (PHOTO_HALF_HEIGHT_M / from_car_m.max(0.1)).atan().to_degrees()).clamp(10.0, 75.0)
}

impl Stand {
    fn sign(&self) -> Stand {
        let (sin, cos) = self.yaw.sin_cos();
        Stand { at: [self.at[0] + (cos * SIGN_RIGHT_OF_CAMERA_M) as f32, self.at[1] - (sin * SIGN_RIGHT_OF_CAMERA_M) as f32], yaw: self.yaw }
    }
}

impl Shown {
    fn detail(&self, i: usize) -> Detail {
        if i == self.next || i + 1 == self.next { Detail::Near } else { Detail::Far }
    }
}

fn beside(line: &[V], i: usize, right_m: f32, seen_from: V, free: &dyn Fn(V, V) -> bool) -> Stand {
    let place = |i: usize, further: f32| {
        let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
        let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let m = right_m + further * right_m.signum();
        Stand { at: [line[i][0] - d[1] * m, line[i][1] + d[0] * m], yaw: (-d[0] as f64).atan2(-d[1] as f64) }
    };
    let tried = (0..=EARLIER_SAMPLES.min(i)).flat_map(|e| FURTHER_M.map(|f| (i - e, f)));
    tried.map(|(i, f)| place(i, f)).find(|s| free(s.at, seen_from) && free(s.sign().at, seen_from)).unwrap_or_else(|| place(i, 0.0))
}

fn behind_a_tree(bake: &assets::bake::LevelBake, p: V, from: V) -> bool {
    let (dx, dz) = (from[0] - p[0], from[1] - p[1]);
    let len2 = (dx * dx + dz * dz).max(1e-6);
    let mid = [p[0] + dx / 2.0, p[1] + dz / 2.0];
    bake.trees_near(mid[0], mid[1], (len2.sqrt() / 2.0 + 10.0) as f64).into_iter().any(|id| {
        let t = &bake.tree_xf[id as usize * 12..];
        let (x, z) = (t[3] - p[0], t[11] - p[1]);
        let on = ((x * dx + z * dz) / len2).clamp(0.0, 1.0);
        (x - dx * on).hypot(z - dz * on) < t[0].hypot(t[8]) * CROWN_SHARE
    })
}

fn stretch(line: &[V], along_m: &[f64], from: f64, to: f64) -> Vec<[f64; 2]> {
    let at = |m: f64| {
        let i = along_m.partition_point(|&a| a <= m).clamp(1, line.len() - 1);
        let t = ((m - along_m[i - 1]) / (along_m[i] - along_m[i - 1]).max(1e-6)).clamp(0.0, 1.0);
        std::array::from_fn(|k| line[i - 1][k] as f64 + (line[i][k] - line[i - 1][k]) as f64 * t)
    };
    let inside = line.iter().zip(along_m).filter(|(_, &m)| m > from && m < to).map(|(p, _)| p.map(f64::from));
    std::iter::once(at(from)).chain(inside).chain([at(to)]).collect()
}

pub fn sites(stage: &Stage, course: &Course, half_widths: &[f32], free: &dyn Fn(V, V) -> bool) -> Vec<Site> {
    let along_m = along(&stage.line);
    course.traps.iter().map(|t| {
        let m = along_m[t.sample];
        let half = |i: usize| half_widths.get(i).copied().unwrap_or(0.0);
        let seen_from = |i: usize| stage.line[along_m.partition_point(|&a| a < along_m[i] - SEEN_FROM_M)];
        Site {
            mph: t.target_mph.max(1) as u32,
            road: stage.line[t.sample],
            camera: beside(&stage.line, t.sample, half(t.sample) + POST_CLEAR_M, seen_from(t.sample), free),
            marks: stretch(&stage.line, &along_m, m - TICKS_BEFORE_M, m + TICKS_AFTER_M),
            width_m: 2.0 * half(t.sample) as f64,
        }
    }).collect()
}

fn stand(out: &mut Mesh, mesh: Mesh, s: &Stand, road_y: f64, height: &dyn Fn(f64, f64) -> f64) {
    let (sin, cos) = s.yaw.sin_cos();
    let turn = |v: &[f32]| [v[0] as f64 * cos + v[2] as f64 * sin, v[1] as f64, v[2] as f64 * cos - v[0] as f64 * sin];
    let (x, z) = (s.at[0] as f64, s.at[1] as f64);
    let foot = height(x, z);
    let base = foot.max(road_y - MOST_BELOW_ROAD_M);
    let m = mesh.lit_at_yaw(s.yaw);
    out.pos.extend(m.pos.chunks(3).map(turn).flat_map(|p| [p[0] + x, p[1] + if p[1] < FOOT_M { foot } else { base }, p[2] + z].map(|v| v as f32)));
    out.nrm.extend(m.nrm.chunks(3).map(turn).flat_map(|n| n.map(|v| v as f32)));
    out.uv.extend(m.uv);
    out.col.extend(m.col);
}

pub fn mesh(sites: &[Site], shown: Shown, height: &dyn Fn(f64, f64) -> f64) -> Mesh {
    let mut out = Mesh::default();
    for (i, s) in sites.iter().enumerate() {
        let detail = shown.detail(i);
        let road_y = height(s.road[0] as f64, s.road[1] as f64);
        stand(&mut out, gatso(detail), &s.camera, road_y, height);
        if shown.flash == Some(i) {
            stand(&mut out, models::speed_trap::flash(), &s.camera, road_y, height);
        }
        stand(&mut out, limit_sign(s.mph, detail), &s.camera.sign(), road_y, height);
        let marks = road_ticks(&s.marks, s.width_m, height);
        out.pos.extend(marks.pos);
        out.nrm.extend(marks.nrm);
        out.uv.extend(marks.uv);
        out.col.extend(marks.col);
    }
    out
}

pub fn most_vertices(traps: usize) -> usize {
    let far = Stand { at: [0.0; 2], yaw: 0.0 };
    let site = Site { mph: 188, road: [0.0; 2], camera: far, marks: vec![[0.0, 0.0], [TICKS_BEFORE_M + TICKS_AFTER_M, 0.0]], width_m: 5.0 };
    let whole = mesh(&vec![site; traps], Shown { next: 1, flash: Some(0) }, &|_, _| 0.0);
    whole.pos.len() / 3 + traps * 6
}

pub fn flash_on(game: &Game) -> bool {
    game.profile.get_setting(FLASH_KEY).and_then(serde_json::Value::as_bool).unwrap_or(true)
}

fn beat_the_finish(run: &Run) -> bool {
    run.traps.as_ref().zip(run.stage.as_ref()).and_then(|(c, s)| c.traps.last().filter(|t| t.sample + 1 == s.line.len())).is_some_and(|t| t.beaten())
}

pub(crate) fn flash_at(since_s: f64, lasts_s: f64, peak: f64) -> f64 {
    peak * (1.0 - since_s / lasts_s.max(1e-6)).clamp(0.0, 1.0).powi(2)
}

impl Game {
    pub fn traps_shown(&self) -> Shown {
        let Some((run, course)) = self.systems.run().and_then(|r| r.traps.as_ref().map(|c| (r, c))) else { return Shown::default() };
        let next = course.next().unwrap_or(course.traps.len());
        let lit = |i: &usize| course.traps[*i].beaten() && run.elapsed_s - course.traps[*i].passed_s < self.config.f64("trap_flash_s");
        let flash = next.checked_sub(1).filter(|_| run.phase == Phase::Driving && flash_on(self)).filter(lit);
        Shown { next, flash }
    }

    pub fn trap_flash(&self) -> f32 {
        let Some(run) = self.systems.run().filter(|_| flash_on(self)) else { return 0.0 };
        let last = match self.systems.attempt.watching_since {
            Some(tick) if beat_the_finish(run) => (self.tick_no - tick) as f64 / TICKS_PER_S,
            None if run.phase == Phase::Driving => run.traps.iter().flat_map(|c| &c.traps).filter(|t| t.beaten()).map(|t| run.elapsed_s - t.passed_s).fold(f64::INFINITY, f64::min),
            _ => return 0.0,
        };
        flash_at(last, self.config.f64("trap_screen_flash_s"), self.config.f64("trap_screen_flash")) as f32
    }

    pub(crate) fn finish_flash(&self, run: &Run) -> Option<Flash> {
        let c = &self.config;
        (beat_the_finish(run) && flash_on(self) && self.systems.attempt.watching_since.is_none()).then(|| Flash { peak: c.f64("trap_screen_flash") as f32, lasts_s: c.f64("trap_screen_flash_s") as f32 })
    }

    pub(crate) fn show_traps(&mut self, stage: &Stage, course: &Course, half_widths: &[f32]) {
        let Some(terrain) = self.streamer.as_ref().map(|s| s.terrain.clone()) else { return };
        let bake = &terrain.bake;
        let free = |p: V, from: V| bake.surface_at(p[0] as f64, p[1] as f64).road <= 0.3 && !behind_a_tree(&bake.raw, p, from);
        if let Some(level) = self.level.as_mut() {
            level.traps = sites(stage, course, half_widths, &free);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(traps: &[usize]) -> (Stage, Course, Vec<f32>) {
        let line: Vec<V> = (0..100).map(|i| [0.0, i as f32 * -4.0]).collect();
        let course = Course::new(&line, traps, &[20.0; 100]);
        let ids = (0..100).collect();
        (Stage { line, ids, length_m: 396.0, exits: Vec::new() }, course, vec![3.0; 100])
    }

    #[test]
    fn the_camera_stands_right_of_the_road_facing_the_car_with_the_sign_on_its_far_side() {
        let (stage, course, widths) = straight(&[50, 60]);
        let s = sites(&stage, &course, &widths, &|_, _| true);
        let sign = s[0].camera.sign();
        assert!(s[0].camera.at[0] > 3.0 && sign.at[0] > s[0].camera.at[0] + 1.0);
        assert!(s[0].camera.at[1] == -200.0 && (sign.at[1] + 200.0).abs() < 0.1, "in line with the camera, where the speed is measured");
        let facing = [s[0].camera.yaw.sin(), s[0].camera.yaw.cos()];
        assert!(facing[1] > 0.99, "back towards the oncoming car: {facing:?}");
    }

    #[test]
    fn only_a_beaten_trap_on_the_finish_line_flashes_as_the_stage_ends() {
        let beats = |last: usize| {
            let (stage, mut course, _) = straight(&[50, last]);
            course.traps[1].passed = Some(crate::world_systems::run::speed_traps::Passed::At(200));
            let mut run = crate::world_systems::run::Run::new("a", "b", 1.0, 1, crate::world_systems::run::Params::from_config(&config::Config::defaults()));
            (run.stage, run.traps) = (Some(stage), Some(course));
            beat_the_finish(&run)
        };
        assert_eq!((beats(99), beats(80)), (true, false));
    }

    #[test]
    fn the_screen_flash_starts_at_its_peak_and_fades_out() {
        let at = |s| flash_at(s, 0.5, 0.8);
        assert_eq!((at(0.0), at(0.5), at(f64::INFINITY)), (0.8, 0.0, 0.0));
        assert!(at(0.1) < 0.8 && at(0.1) > at(0.3) && at(0.3) > 0.0);
    }

    #[test]
    fn a_beaten_trap_is_photographed_once_just_after_the_car_has_passed_it() {
        use crate::world_systems::run::speed_traps::Passed;
        let (_, mut course, _) = straight(&[25, 50]);
        let mut photos = Photos::default();
        let mut due = |course: &Course, past_m: f32| photos.due(Some(course), [0.0, -100.0 - past_m]);
        assert_eq!(due(&course, 7.0), None, "not beaten");
        course.traps[0].passed = Some(Passed::At(200));
        assert_eq!([1.0, 7.0, 8.0].map(|m| due(&course, m)), [None, Some(0), None]);
        course.restart();
        assert_eq!(due(&course, -50.0), None);
        course.traps[0].passed = Some(Passed::At(200));
        assert_eq!(due(&course, 7.0), Some(0), "a restarted stage takes new ones");
        course.traps[1].passed = Some(Passed::At(1));
        assert_eq!(due(&course, 107.0), None, "too slow for a ticket");
        assert_eq!(photos.taken(), [true, false]);
        assert_eq!((photos.due(None, [0.0; 2]), photos.taken()), (None, &[][..]));
    }

    #[test]
    fn down_a_bank_the_camera_and_sign_stay_as_high_as_the_road_on_longer_posts() {
        let (stage, course, widths) = straight(&[50]);
        let s = sites(&stage, &course, &widths, &|_, _| true);
        let ys = |drop: f64| {
            let m = mesh(&s, Shown::default(), &|x, _| if x > 4.0 { -drop } else { 0.0 });
            m.pos.chunks(3).filter(|p| p[0] > 4.0).map(|p| p[1]).fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)))
        };
        let (flat, bank) = (ys(0.0), ys(2.0));
        assert!((bank.0 + 2.0).abs() < 0.01, "its feet stay on the ground");
        assert!((flat.1 - bank.1 - 0.2).abs() < 0.01, "{flat:?} {bank:?}");
    }

    #[test]
    fn nothing_stands_on_another_road() {
        let (stage, course, widths) = straight(&[50]);
        let free = |p: V, _: V| p[0] < 4.0 || p[0] >= 7.0;
        assert!(sites(&stage, &course, &widths, &free)[0].camera.at[0] >= 7.0);
    }

    #[test]
    fn a_tree_on_the_way_to_it_hides_it() {
        let tree = [4.0, 0.0, 0.0, 5.0, 0.0, 8.0, 0.0, 0.0, 0.0, 0.0, 4.0, 10.0];
        let bake = assets::bake::LevelBake { size: 1000.0, tree_tile_n: 1, tree_tile_first: vec![0, 1], tree_xf: std::sync::Arc::new(tree.to_vec()), ..Default::default() };
        assert!(behind_a_tree(&bake, [5.0, 0.0], [5.0, 30.0]));
        assert!(!behind_a_tree(&bake, [8.0, 0.0], [8.0, 30.0]));
    }

    #[test]
    fn the_merged_mesh_fits_its_slot_and_only_the_traps_at_hand_are_detailed() {
        let traps: Vec<usize> = (1..=6).map(|i| i * 15).collect();
        let (stage, mut course, widths) = straight(&traps);
        course.traps.iter_mut().for_each(|t| t.target_mph = 188);
        let s = sites(&stage, &course, &widths, &|_, _| true);
        let size = |shown| mesh(&s, shown, &|_, _| 0.0).pos.len() / 3;
        let (middle, all_far) = (size(Shown { next: 3, flash: Some(2) }), size(Shown { next: 9, flash: None }));
        assert!(all_far < middle && middle <= most_vertices(6), "{all_far} {middle}");
    }
}
