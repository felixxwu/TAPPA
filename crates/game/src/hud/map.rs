//! Shared minimap and map types, colours and world-to-screen maths.

pub type V = [f32; 2];

pub const OUTSIDE: [f32; 4] = [0.06, 0.058, 0.05, 1.0];
pub const ROUTE: [f32; 4] = [0.25, 0.8, 0.95, 1.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapView {
    pub size: V,
    pub center: V,
    pub zoom: f32,
    pub size_m: f32,
}

impl MapView {
    pub fn fit_zoom(&self) -> f32 {
        self.size[0].min(self.size[1]) / self.size_m
    }

    pub fn to_screen(&self, w: V) -> V {
        [self.size[0] / 2.0 + (w[0] - self.center[0]) * self.zoom, self.size[1] / 2.0 + (w[1] - self.center[1]) * self.zoom]
    }

    pub fn to_world(&self, s: V) -> V {
        [self.center[0] + (s[0] - self.size[0] / 2.0) / self.zoom, self.center[1] + (s[1] - self.size[1] / 2.0) / self.zoom]
    }
}
