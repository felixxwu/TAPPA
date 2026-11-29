//! Display stretch maths (`display_stretch.gd`): the logical frame size for a window and the safe-area insets, as pure functions.

pub type V2 = [f32; 2];

/// Landscape during a benchmark even when the window is portrait, so the 3D pass does a representative pixel count.
pub fn benchmark_window_size(size: (i32, i32), benchmark_active: bool) -> (i32, i32) {
    if benchmark_active && size.1 > size.0 { (size.1, size.0) } else { size }
}

/// Logical height: a positive benchmark height wins, then a positive configured one, then the window's; `design` for a degenerate window.
pub fn design_height_for(window: (i32, i32), bench_active: bool, bench_height: i64, config_height: i64, design: f64) -> f64 {
    if bench_active && bench_height > 0 {
        bench_height as f64
    } else if config_height > 0 {
        config_height as f64
    } else if window.1 > 0 {
        window.1 as f64
    } else {
        design
    }
}

/// Height stays `design_height`; width follows the window's aspect shrunk by `stretch`, so scaling it back out widens the frame.
pub fn logical_size(window: (i32, i32), stretch: f64, design_height: f64) -> (i32, i32) {
    let factor = stretch.max(0.01);
    let h = design_height.max(1.0);
    if window.1 <= 0 {
        return (h as i32, h as i32);
    }
    let width = (h * window.0 as f64 / window.1 as f64 / factor).round() as i32;
    (width.max(1), h as i32)
}

/// Safe-area insets `[start (left, top), end (right, bottom)]` in logical pixels, from the window size and the OS safe area `(x, y, w, h)` in window pixels.
pub fn safe_insets(window: (i32, i32), safe_px: (i32, i32, i32, i32), logical: (i32, i32)) -> [V2; 2] {
    if window.0 <= 0 || window.1 <= 0 || safe_px.2 <= 0 || safe_px.3 <= 0 {
        return [[0.0; 2]; 2];
    }
    let to_logical = [logical.0 as f32 / window.0 as f32, logical.1 as f32 / window.1 as f32];
    let start = [(safe_px.0 as f32).max(0.0), (safe_px.1 as f32).max(0.0)];
    let end = [(window.0 as f32 - (safe_px.0 + safe_px.2) as f32).max(0.0), (window.1 as f32 - (safe_px.1 + safe_px.3) as f32).max(0.0)];
    let scale = |v: V2| [(v[0] * to_logical[0]).round(), (v[1] * to_logical[1]).round()];
    [scale(start), scale(end)]
}

/// How far a point anchored at `anchor` (0..1 per axis) moves to land at the same anchor inside the safe area.
pub fn safe_shift(anchor: V2, start: V2, end: V2) -> V2 {
    [start[0] + (-end[0] - start[0]) * anchor[0], start[1] + (-end[1] - start[1]) * anchor[1]]
}
