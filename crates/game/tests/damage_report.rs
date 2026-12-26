//! The damage report: its panels stay inside the room they are given, and every grade word fits beside the drawn car.

use game::pages::damage::{layout, paint, DamageReport, Grade};
use ui::{DrawList, FontMetrics, Rect};

fn font() -> Option<FontMetrics> {
    let bytes = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn")?;
    Some(FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap())
}

#[test]
fn every_word_of_the_worst_damage_stays_inside_its_panel_and_off_the_drawn_car() {
    let Some(font) = font() else { return };
    for (w, h) in [(368.0, 420.0), (600.0, 300.0), (912.0, 460.0), (1184.0, 440.0), (1500.0, 440.0)] {
        let area = Rect::new(20.0, 100.0, w, h);
        for grade in [Grade::Ok, Grade::Light, Grade::Heavy, Grade::Severe] {
            let r = DamageReport { stage: 1, timeline: vec![1.0, 0.5], health: 0.5, engine_pos: 0.85, radiator: grade, tyres: [grade; 4], nose_left: [false; 4], dampers: [grade; 4] };
            let mut out = DrawList::default();
            paint(&r, 6, 10.0, area, &font, &mut out);
            let lay = layout(area);
            for q in &out.quads {
                let [x, y, qw, qh] = q.rect;
                assert!(x >= area.x - 4.0 && x + qw <= area.right() + 4.0 && y >= area.y - 4.0 && y + qh <= area.bottom() + 4.0, "{w}x{h} {grade:?}: {:?}", q.rect);
                if lay.health.is_some() && q.uv[0] >= 0.0 && x < lay.car.right() && y > lay.car.y + 30.0 {
                    let from_middle = (x + qw * 0.5 - lay.car.center()[0]).abs();
                    assert!(from_middle > 104.0, "{w}x{h} {grade:?}: a letter at {:?} is drawn over the car", q.rect);
                }
            }
        }
    }
}

#[test]
fn the_drawn_car_shows_the_total_health_as_its_engine() {
    let Some(font) = font() else { return };
    let area = Rect::new(20.0, 100.0, 1184.0, 440.0);
    let car = layout(area).car;
    let in_the_car_panel = |health: f32| {
        let r = DamageReport { stage: 1, timeline: vec![1.0, health], health, engine_pos: 0.85, radiator: Grade::Ok, tyres: [Grade::Ok; 4], nose_left: [false; 4], dampers: [Grade::Ok; 4] };
        let mut out = DrawList::default();
        paint(&r, 6, 10.0, area, &font, &mut out);
        let color = game::hud::hud::gauge_color(health * game::hud::hud::HP_HUE_FULL);
        let hurt: Vec<_> = out.quads.iter().filter(|q| q.color == color && q.rect[0] < car.right()).collect();
        let letters = hurt.iter().filter(|q| q.uv[0] >= 0.0).count();
        (letters, hurt.len() - letters)
    };
    let (letters, block) = in_the_car_panel(0.2);
    assert_eq!(letters, "20%".len());
    assert!(block > 0, "the engine block takes the health's colour");
}

#[test]
fn the_engine_is_drawn_where_the_car_carries_it_between_the_axles() {
    let Some(font) = font() else { return };
    let area = Rect::new(20.0, 100.0, 1184.0, 440.0);
    let car = layout(area).car;
    let engine_y = |engine_pos: f32| {
        let r = DamageReport { stage: 1, timeline: vec![0.2], health: 0.2, engine_pos, radiator: Grade::Ok, tyres: [Grade::Ok; 4], nose_left: [false; 4], dampers: [Grade::Ok; 4] };
        let mut out = DrawList::default();
        paint(&r, 6, 10.0, area, &font, &mut out);
        let color = game::hud::hud::gauge_color(0.2 * game::hud::hud::HP_HUE_FULL);
        let block = out.quads.iter().filter(|q| q.color == color && q.rect[0] < car.right()).max_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3]))).unwrap();
        block.rect[1] + block.rect[3] * 0.5
    };
    let (front, middle, rear) = (engine_y(1.0), engine_y(0.5), engine_y(0.0));
    assert!(front < middle && middle < rear);
    assert!((middle - (front + rear) * 0.5).abs() <= 1.0);
}
