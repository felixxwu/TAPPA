use config::Config;
use game::hud::live::mirror_rect;
use render::mirror::Config as Inset;

fn within(a: [f32; 4], b: [f32; 4], px: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= px)
}

#[test]
fn the_label_box_matches_the_drawn_inset_in_the_window_and_in_screenshots() {
    let c = Config::defaults();
    let stretch = c.f64("horizontal_stretch") as f32;
    let inset = Inset::from_config(&c);
    for window in [[1280, 720], [1920, 1080], [400, 640], [800, 1000]] {
        let frame = ui::stretch::logical_size(window, stretch, 720.0);
        let drawn = inset.rect([frame[0] as u32, frame[1] as u32]).map(|v| v as f32);
        let (sx, sy) = (window[0] as f32 / frame[0] as f32, window[1] as f32 / frame[1] as f32);
        let on_window = [drawn[0] * sx, drawn[1] * sy, drawn[2] * sx, drawn[3] * sy];
        let (window_f, frame_f) = (window.map(|v| v as f32), frame.map(|v| v as f32));
        let presented = ui::stretch::frame_stretch(window_f, frame_f);
        assert!(within(mirror_rect(window_f, &c, presented), on_window, 2.0), "window {window:?}");
        let unstretched = ui::stretch::frame_stretch(frame_f, frame_f);
        assert!(within(mirror_rect(frame_f, &c, unstretched), drawn, 0.0), "screenshot of {window:?}");
    }
}
