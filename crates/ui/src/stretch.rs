//! How the window maps to the UI's logical frame, and the phone safe-area insets (`display_stretch.gd`).

pub const DESIGN_HEIGHT: f32 = 400.0;

pub fn logical_size(window: [i32; 2], stretch: f32, design_height: f32) -> [i32; 2] {
    let factor = stretch.max(0.01);
    let h = design_height.max(1.0);
    if window[1] <= 0 {
        return [h as i32, h as i32];
    }
    let width = (h * window[0] as f32 / window[1] as f32 / factor).round();
    [(width as i32).max(1), h as i32]
}

/// Window pixels of the safe area (x, y, w, h) to (start, end) insets in logical pixels: left/top and right/bottom.
pub fn safe_insets(window: [i32; 2], safe: [i32; 4], logical: [i32; 2]) -> [[f32; 2]; 2] {
    if window[0] <= 0 || window[1] <= 0 || safe[2] <= 0 || safe[3] <= 0 {
        return [[0.0; 2]; 2];
    }
    let k = [logical[0] as f32 / window[0] as f32, logical[1] as f32 / window[1] as f32];
    let start = [safe[0].max(0) as f32, safe[1].max(0) as f32];
    let end = [(window[0] - (safe[0] + safe[2])).max(0) as f32, (window[1] - (safe[1] + safe[3])).max(0) as f32];
    [[(start[0] * k[0]).round(), (start[1] * k[1]).round()], [(end[0] * k[0]).round(), (end[1] * k[1]).round()]]
}

pub fn benchmark_window_size(size: [i32; 2], benchmark_active: bool) -> [i32; 2] {
    if benchmark_active && size[1] > size[0] {
        [size[1], size[0]]
    } else {
        size
    }
}

pub fn design_height_for(window: [i32; 2], bench_active: bool, bench_height: i32, config_height: i32) -> f32 {
    if bench_active && bench_height > 0 {
        bench_height as f32
    } else if config_height > 0 {
        config_height as f32
    } else if window[1] > 0 {
        window[1] as f32
    } else {
        DESIGN_HEIGHT
    }
}

/// How far an edge anchored at `anchor` (0 = start side, 1 = end side) moves for the given insets.
pub fn safe_shift(anchor: [f32; 2], start: [f32; 2], end: [f32; 2]) -> [f32; 2] {
    [start[0] + (-end[0] - start[0]) * anchor[0], start[1] + (-end[1] - start[1]) * anchor[1]]
}

/// Whole device pixels per UI pixel for a window `height` px tall: the integer nearest the design height, never below 1, so every glyph pixel covers the same number of device pixels.
pub fn device_scale(height: u32, design_height: f32) -> u32 {
    ((height as f32 / design_height.max(1.0)).round() as u32).max(1)
}

/// The UI frame for a window drawn at an integer scale: (laid-out size in UI px, size the shader maps to the window exactly, scale). The shader size may be fractional, so a UI pixel is always exactly `scale` device pixels.
pub fn pixel_frame(window: [u32; 2], design_height: f32) -> ([f32; 2], [f32; 2], u32) {
    let n = device_scale(window[1], design_height);
    let exact = [window[0].max(1) as f32 / n as f32, window[1].max(1) as f32 / n as f32];
    ([exact[0].floor().max(1.0), exact[1].floor().max(1.0)], exact, n)
}
