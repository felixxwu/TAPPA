//! Slides a part of the driving screen in from its edge when a stage starts, the reverse of how the ready screen leaves.

use crate::pages::ready::{LEAVE_S, PATTERN_PERIOD};
use ui::draw::Quad;

#[derive(Default)]
pub struct Arrival {
    left_s: f32,
}

impl Arrival {
    pub fn waiting() -> Arrival {
        Arrival { left_s: LEAVE_S }
    }

    pub fn step(&mut self, dt: f32) {
        self.left_s = (self.left_s - dt).max(0.0);
    }

    pub fn away(&self) -> f32 {
        (self.left_s / LEAVE_S).powi(2)
    }

    fn speed(&self) -> f32 {
        if self.left_s < LEAVE_S { 2.0 * self.left_s / LEAVE_S.powi(2) } else { 0.0 }
    }

    pub fn from_top(&self, quads: &mut [Quad], inset: f32, shutter_s: f32) {
        let far = quads.iter().map(|q| q.rect[1] + q.rect[3]).fold(0.0, f32::max) + inset;
        self.shift(quads, -1.0, far, shutter_s);
    }

    pub fn from_bottom(&self, quads: &mut [Quad], screen_h: f32, inset: f32, shutter_s: f32) {
        let far = screen_h - quads.iter().map(|q| q.rect[1]).fold(screen_h, f32::min) + inset;
        self.shift(quads, 1.0, far, shutter_s);
    }

    fn shift(&self, quads: &mut [Quad], toward: f32, far: f32, shutter_s: f32) {
        let by = toward * (far * self.away() / PATTERN_PERIOD).ceil() * PATTERN_PERIOD;
        let path = [0.0, far * self.speed() * shutter_s];
        for q in quads {
            *q = q.moved([0.0, by]).blurred(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::{DrawList, Rect};

    fn quads() -> Vec<Quad> {
        let mut out = DrawList::default();
        for r in [Rect::new(10.0, 18.0, 50.0, 40.0), Rect::new(60.0, 30.0, 50.0, 100.0)] {
            out.solid(r, [1.0; 4]);
        }
        out.quads
    }

    #[test]
    fn a_part_starts_off_its_edge_and_ends_in_place() {
        let mut a = Arrival::waiting();
        let (mut top, mut bottom) = (quads(), quads());
        a.from_top(&mut top, 20.0, 0.01);
        a.from_bottom(&mut bottom, 720.0, 20.0, 0.01);
        assert!(top.iter().all(|q| q.rect[1] + q.rect[3] <= -20.0));
        assert!(bottom.iter().all(|q| q.rect[1] >= 740.0));
        a.step(LEAVE_S * 0.5);
        let mut halfway = quads();
        a.from_top(&mut halfway, 20.0, 0.01);
        assert!(halfway[0].blur[1] > 0.0 && top[0].blur == [0.0; 2], "only a part on the move blurs");
        assert!(halfway[0].rect[1] > top[0].rect[1] && halfway[0].rect[1] < 18.0);
        a.step(LEAVE_S);
        let mut there = quads();
        a.from_top(&mut there, 20.0, 0.01);
        a.from_bottom(&mut there, 720.0, 20.0, 0.01);
        assert!(there.iter().all(|q| q.blur == [0.0; 2]));
        assert_eq!(there.iter().map(|q| q.rect).collect::<Vec<_>>(), quads().iter().map(|q| q.rect).collect::<Vec<_>>());
    }
}
