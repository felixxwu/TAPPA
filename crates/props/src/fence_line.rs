//! A fence or hedge cut into short spans, with the ones too near a road left out, read by both the collider and the drawn mesh so they agree.

use glam::Vec2;

const FENCE_SPAN_M: f32 = 2.5;
const HEDGE_SPAN_M: f32 = 1.0;
const ROAD_CLEAR_M: f32 = 0.75;

pub fn clear_of_road(distance: f32, half_width: f32) -> bool {
    distance > half_width + ROAD_CLEAR_M
}

pub struct FenceLine {
    pub(crate) points: Vec<Vec2>,
    pub(crate) corner: Vec<bool>,
    pub(crate) stands: Vec<bool>,
}

impl FenceLine {
    pub fn new(hedge: bool, corners: &[[f32; 2]], clear: &dyn Fn(f32, f32) -> bool) -> FenceLine {
        FenceLine::with_span(if hedge { HEDGE_SPAN_M } else { FENCE_SPAN_M }, corners, clear)
    }

    pub(crate) fn with_span(span_m: f32, corners: &[[f32; 2]], clear: &dyn Fn(f32, f32) -> bool) -> FenceLine {
        let (mut points, mut corner) = (Vec::new(), Vec::new());
        for w in corners.windows(2) {
            let (a, b) = (Vec2::from(w[0]), Vec2::from(w[1]));
            let n = (a.distance(b) / span_m).ceil() as usize;
            for k in 0..n {
                points.push(a + (b - a) * (k as f32 / n as f32));
                corner.push(k == 0);
            }
        }
        if let (true, Some(&last)) = (corners.len() > 1, corners.last()) {
            points.push(last.into());
            corner.push(true);
        }
        let clear = |p: Vec2| clear(p.x, p.y);
        let stands = points.windows(2).map(|w| clear(w[0]) && clear(w[1]) && clear(w[0] + (w[1] - w[0]) * 0.5)).collect();
        FenceLine { points, corner, stands }
    }

    pub fn standing(&self) -> impl Iterator<Item = [[f32; 2]; 2]> + '_ {
        self.points.windows(2).zip(&self.stands).filter(|(_, stands)| **stands).map(|(w, _)| [w[0].to_array(), w[1].to_array()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn road_clearance_adds_a_margin_to_the_half_width() {
        assert!(clear_of_road(5.0, 2.0));
        assert!(!clear_of_road(2.5, 2.0));
    }

    #[test]
    fn a_line_of_fewer_than_two_points_has_no_spans() {
        for corners in [&[][..], &[[1.0, 2.0]]] {
            let line = FenceLine::new(false, corners, &|_, _| true);
            assert!(line.points.is_empty() && line.standing().next().is_none());
        }
    }

    #[test]
    fn a_span_with_only_its_middle_on_a_road_is_left_out() {
        let line = FenceLine::with_span(4.0, &[[0.0, 0.0], [12.0, 0.0]], &|x, _| (x - 6.0).abs() > 0.5);
        assert_eq!(line.standing().collect::<Vec<_>>(), [[[0.0, 0.0], [4.0, 0.0]], [[8.0, 0.0], [12.0, 0.0]]]);
    }
}
