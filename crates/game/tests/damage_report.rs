//! The damage report's two cards: they sit either side of the orbiting car, inside the frame, and every grade word fits its column.

use game::pages::damage::{layout, paint, DamageReport, Grade, DAMPER_WORDS, TYRE_WORDS};
use ui::{theme, DrawList, FontMetrics, Rect};

fn font() -> Option<FontMetrics> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/neutral/fonts/Jersey10.ttf.tapn");
    let bytes = std::fs::read(path).ok()?;
    FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).ok()
}

#[test]
fn the_two_cards_sit_either_side_of_the_car_inside_the_frame() {
    let Some(font) = font() else { return };
    for (w, h) in [(1024.0, 768.0), (1280.0, 720.0), (1920.0, 1080.0)] {
        let lay = layout(Rect::new(0.0, 0.0, w, h), &font);
        for card in [lay.health, lay.check] {
            assert!(card.x >= 0.0 && card.y >= 0.0 && card.x + card.w <= w && card.y + card.h <= h, "{w}x{h}");
        }
        assert!(lay.health.x + lay.health.w + 0.2 * w <= lay.check.x, "{w}x{h}: the car needs the middle of the frame");
    }
}

#[test]
fn every_grade_word_fits_its_column_inside_the_check_card() {
    let Some(font) = font() else { return };
    let lay = layout(Rect::new(0.0, 0.0, 1280.0, 720.0), &font);
    let card_right = lay.check.x + lay.check.w;
    for (x, words) in [(lay.check_cols[1], &TYRE_WORDS[..]), (lay.check_cols[2], &DAMPER_WORDS[..])] {
        for word in words {
            assert!(x + font.width(word, theme::BODY) <= card_right, "{word}");
        }
    }
}

#[test]
fn the_cards_are_fully_opaque_once_revealed() {
    let Some(font) = font() else { return };
    let area = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let report = DamageReport { stage: 1, timeline: vec![1.0, 0.5], health: 0.5, radiator: Grade::Ok, tyres: [Grade::Ok; 4], dampers: [Grade::Ok; 4] };
    let mut list = DrawList::default();
    paint(&report, 10.0, area, &font, &mut list);
    let lay = layout(area, &font);
    for card in [lay.health, lay.check] {
        let quad = list.quads.iter().find(|q| q.rect == [card.x, card.y, card.w, card.h]).expect("a card is drawn");
        assert_eq!(quad.color[3], 1.0);
    }
}
