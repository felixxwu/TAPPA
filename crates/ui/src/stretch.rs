//! How the window maps to the UI's logical frame, and the phone safe-area insets.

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

pub fn frame_stretch(screen: [f32; 2], frame: [f32; 2]) -> f32 {
    (screen[0] / frame[0].max(1.0)) * (frame[1].max(1.0) / screen[1].max(1.0))
}

pub fn mirror_inset(frame: [f32; 2], width_frac: f32, aspect: f32, top_frac: f32) -> [f32; 4] {
    let (w, h) = (frame[0].max(1.0), frame[1].max(1.0));
    let mw = (w * width_frac).round().clamp(1.0, w);
    let mh = (mw / aspect.max(0.01)).round().clamp(1.0, h);
    let x = ((w - mw) * 0.5).floor();
    let y = (h * top_frac).round().clamp(0.0, h - mh);
    [x, y, mw, mh]
}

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

pub fn safe_shift(anchor: [f32; 2], start: [f32; 2], end: [f32; 2]) -> [f32; 2] {
    [start[0] + (-end[0] - start[0]) * anchor[0], start[1] + (-end[1] - start[1]) * anchor[1]]
}

pub fn device_scale(height: u32, design_height: f32) -> u32 {
    ((height as f32 / design_height.max(1.0)).round() as u32).max(1)
}

const PORTRAIT_MIN_W: u32 = 360;

pub fn pixel_frame(window: [u32; 2], design_height: f32) -> ([f32; 2], [f32; 2], u32) {
    let by_height = device_scale(window[1], design_height);
    let n = if window[1] > window[0] { by_height.min((window[0] / PORTRAIT_MIN_W).max(1)) } else { by_height };
    let exact = [window[0].max(1) as f32 / n as f32, window[1].max(1) as f32 / n as f32];
    ([exact[0].floor().max(1.0), exact[1].floor().max(1.0)], exact, n)
}
