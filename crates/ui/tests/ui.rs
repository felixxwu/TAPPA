use ui::layout::{Align, Focus, Grow, Kind, NodeId, Rect, Tree};
use ui::nav::{check_navigable, first_focusable, input_blocked, verify_pages, Action, Nav, Opts, Outcome, PageDef};
use ui::text::test_font;
use ui::theme::{self, Role};
use ui::{paint, DrawList};

fn font() -> ui::FontMetrics {
    test_font(8.0)
}

fn page(t: &mut Tree) -> NodeId {
    let root = t.add(None, Kind::Control);
    t.full_rect(root);
    root
}

fn column(t: &mut Tree, n: usize) -> (NodeId, Vec<NodeId>) {
    let root = page(t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    t.full_rect(v);
    let bs = (0..n)
        .map(|i| {
            let b = t.row_button(v, &format!("OPT {i}"));
            t.m(b).min = [120.0, 30.0];
            b
        })
        .collect();
    (root, bs)
}

fn attached(t: &mut Tree, root: NodeId, opts: Opts) -> usize {
    let nav = Nav::attach(t, root, opts);
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 300.0), &font());
    Nav::update(t, nav);
    nav
}

fn back() -> Opts {
    Opts { has_back: true, ..Default::default() }
}

#[test]
fn map_action_row_lays_out_to_the_pinned_boxes() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let row = t.add(Some(root), Kind::HBox { sep: theme::FONT_SIZE as f32 });
    {
        let n = t.m(row);
        n.anchors = [0.0, 1.0, 0.0, 1.0];
        n.offsets = [theme::FONT_SIZE as f32, -(theme::FONT_SIZE + theme::MENU_ROW_H) as f32, 0.0, -theme::FONT_SIZE as f32];
        n.grow[1] = Grow::Begin;
    }
    for text in ["< BACK", "ALL DELIVERY JOBS"] {
        let b = t.row_button(row, text);
        t.m(b).min = [theme::BUTTON_MIN_W as f32, theme::MENU_ROW_H as f32];
    }
    t.layout(root, Rect::new(0.0, 0.0, 1280.0, 720.0), &font());
    let got: Vec<(String, [f32; 4])> = t.boxes(root).into_iter().map(|(n, r)| (n, [r.x, r.y, r.w, r.h])).collect();
    let want = [
        ("Control", [0.0, 0.0, 1280.0, 720.0]),
        ("HBoxContainer", [18.0, 648.0, 666.0, 54.0]),
        ("< BACK", [18.0, 648.0, 324.0, 54.0]),
        ("ALL DELIVERY JOBS", [360.0, 648.0, 324.0, 54.0]),
    ];
    assert_eq!(got, want.map(|(n, r)| (n.to_string(), r)));
}

#[test]
fn box_container_shares_leftover_by_ratio_and_keeps_minimums() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let h = t.add(Some(root), Kind::HBox { sep: 10.0 });
    t.full_rect(h);
    let ids: Vec<NodeId> = [(100.0, true, 1.0), (50.0, true, 3.0), (30.0, false, 1.0)]
        .iter()
        .map(|&(w, expand, ratio)| {
            let c = t.add(Some(h), Kind::Control);
            let n = t.m(c);
            n.min = [w, 10.0];
            n.h_expand = expand;
            n.ratio = ratio;
            c
        })
        .collect();
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 100.0), &font());
    let w: Vec<f32> = ids.iter().map(|&i| t.n(i).rect.w).collect();
    assert_eq!(w[2], 30.0);
    assert_eq!(w[0] + w[1] + w[2] + 20.0, 400.0, "children and separations fill the box");
    assert!(w[0] >= 100.0 && w[1] >= 50.0);
    assert!((w[1] / w[0] - 3.0).abs() < 1e-3 || w[0] == 100.0, "ratio holds unless a minimum wins");
}

#[test]
fn panel_margin_center_and_alignment() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let p = t.add(Some(root), Kind::Panel);
    t.full_rect(p);
    t.m(p).style = Some(theme::panel_box(1.0, 10));
    let c = t.add(Some(p), Kind::Center);
    let leaf = t.add(Some(c), Kind::Control);
    t.m(leaf).min = [21.0, 11.0];
    t.layout(root, Rect::new(0.0, 0.0, 200.0, 100.0), &font());
    assert_eq!(t.n(c).rect, Rect::new(10.0, 10.0, 180.0, 80.0));
    assert_eq!(t.n(leaf).rect, Rect::new(10.0 + 79.0, 10.0 + 34.0, 21.0, 11.0), "centred on whole pixels");

    let mut t = Tree::new();
    let v = t.add(None, Kind::VBox { sep: 0.0 });
    let kid = t.add(Some(v), Kind::Control);
    t.m(kid).min = [20.0, 10.0];
    t.m(kid).h_align = Align::End;
    t.layout(v, Rect::new(0.0, 0.0, 100.0, 50.0), &font());
    assert_eq!(t.n(kid).rect, Rect::new(80.0, 0.0, 20.0, 10.0));
}

#[test]
fn a_capped_width_keeps_its_alignment_edge() {
    for (align, x) in [(Align::Begin, 0.0), (Align::Center, 45.0), (Align::End, 90.0)] {
        let mut t = Tree::new();
        let v = t.add(None, Kind::VBox { sep: 0.0 });
        let kid = t.add(Some(v), Kind::Control);
        t.m(kid).min = [20.0, 10.0];
        t.m(kid).max_w = 10.0;
        t.m(kid).h_align = align;
        t.layout(v, Rect::new(0.0, 0.0, 100.0, 50.0), &font());
        assert_eq!(t.n(kid).rect, Rect::new(x, 0.0, 10.0, 10.0), "{align:?}");
    }
}

#[test]
fn scroll_container_clips_and_clamps() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let s = t.add(Some(root), Kind::Scroll { follow_focus: false, scroll_y: 9999.0 });
    t.full_rect(s);
    let v = t.add(Some(s), Kind::VBox { sep: 0.0 });
    for _ in 0..10 {
        let b = t.row_button(v, "X");
        t.m(b).min = [10.0, 30.0];
    }
    t.layout(root, Rect::new(0.0, 0.0, 100.0, 100.0), &font());
    assert_eq!(t.n(v).rect.y, -240.0, "scrolled to the end, not past it");
    let mut d = DrawList::default();
    paint(&t, root, &font(), &mut d);
    assert!(!d.quads.is_empty());
    assert!(d.quads.iter().all(|q| q.rect[1] >= 0.0 && q.rect[1] + q.rect[3] <= 100.0));
}

#[test]
fn the_whole_page_is_one_quad_list_and_text_uses_whole_multiples() {
    let mut t = Tree::new();
    let (root, _) = column(&mut t, 2);
    t.title(root, "paused");
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 300.0), &font());
    let mut d = DrawList::default();
    paint(&t, root, &font(), &mut d);
    let glyph_quads = d.quads.iter().filter(|q| q.uv[0] >= 0.0);
    for q in glyph_quads {
        let (w, h) = (q.rect[2], q.rect[3]);
        assert!(w.fract() == 0.0 && h.fract() == 0.0 && q.rect[0].fract() == 0.0 && q.rect[1].fract() == 0.0, "whole pixels");
        assert!(h % 12.0 == 0.0 && w / (q.uv[2]) == h / q.uv[3], "scaled by a whole multiple of the 18 px glyph");
    }
}

#[test]
fn real_font_metrics_keep_the_pinned_line_heights() {
    let Some(bytes) = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn") else { return };
    let f = ui::FontMetrics::from_font(&assets::font::Font::load(&bytes).unwrap()).unwrap();
    assert_eq!(f.height(1), 20.0);
    assert_eq!(f.height(2), 39.0, "the 36 px label height in the menus golden");
    assert_eq!(f.atlas.coverage.len(), (f.atlas.width * f.atlas.height) as usize);
    assert!(f.width("RESUME", 1) > 0.0);
}

#[test]
fn theme_helpers_follow_the_house_rules() {
    assert_eq!(theme::FONT_SIZE, theme::px(10.0));
    assert_eq!(theme::MENU_ROW_H, theme::px(30.0));
    assert_eq!(theme::px(0.0), 0);
    assert_eq!(theme::FONT_SIZE % 18, 0, "text is only drawn at 18 px or a multiple");
    assert_eq!(theme::TITLE_FONT_SIZE, theme::FONT_SIZE * 2);
    assert_eq!(theme::caps("Continue"), "CONTINUE");

    let mut t = Tree::new();
    let root = t.add(None, Kind::VBox { sep: 0.0 });
    let b = t.button(root, "Settings");
    assert!(matches!(&t.n(b).kind, Kind::Button { text, .. } if text == "SETTINGS"));
    assert_eq!(t.n(b).min[1], theme::MENU_ROW_H as f32);
    assert_eq!(t.n(b).focus, Focus::None, "menu buttons take no cursor until a nav attaches");
    let m = t.label(root, "$88,052", Role::Gold);
    assert_eq!(t.n(m).color, theme::GOLD);
    let ti = t.title(root, "Choose a name");
    assert!(matches!(&t.n(ti).kind, Kind::Label { mult: 2, text, .. } if text == "CHOOSE A NAME"));
}

#[test]
fn box_styles() {
    let (sel, color) = theme::mark_selected(true);
    assert_eq!(sel.underline, Some((theme::HIGHLIGHT_LINE, theme::GREEN)));
    assert_eq!(color, theme::GREEN);
    assert_eq!(theme::mark_selected(false).0.underline, None);
    let p = theme::panel_box(1.0, 18);
    assert_eq!((p.bg, p.outline, p.margin), (theme::BLACK, Some(theme::LINE), [18.0; 4]));
    assert_eq!(theme::panel_box(0.0, 18).outline, None, "an invisible box has no outline either");
}

fn styled(b: theme::BoxStyle, time: f32) -> DrawList {
    let mut d = DrawList::default();
    d.time = time;
    d.style_box(Rect::new(100.0, 100.0, 200.0, 60.0), &b);
    d
}

fn bounds(d: &DrawList) -> [f32; 4] {
    d.quads.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, q| [b[0].min(q.rect[0]), b[1].min(q.rect[1]), b[2].max(q.rect[0] + q.rect[2]), b[3].max(q.rect[1] + q.rect[3])])
}

#[test]
fn a_box_stays_inside_its_rect_selected_or_not() {
    for selected in [false, true] {
        for t in [0.0, 0.4, 1.7] {
            for b in [theme::default_button_box(selected, false), theme::main_button_box(selected)] {
                assert_eq!(bounds(&styled(b, t)), [100.0, 100.0, 300.0, 160.0]);
            }
        }
    }
}

#[test]
fn a_panel_is_plain_black_with_one_colour_of_outline() {
    let d = styled(theme::panel_box(1.0, 0), 0.0);
    assert!(d.quads.iter().all(|q| q.color == theme::BLACK || q.color == theme::LINE));
}

#[test]
fn the_selected_main_button_has_an_underline_that_shows_on_its_green() {
    let b = theme::main_button_box(true);
    assert!(b.underline.is_some_and(|(_, c)| c != b.bg));
    assert_eq!(theme::main_button_box(false).underline, None);
}

#[test]
fn the_highlight_moves_with_time() {
    let b = theme::default_button_box(true, false);
    assert_ne!(styled(b, 0.0).quads, styled(b, 0.4).quads);
    let plain = theme::default_button_box(false, false);
    assert_eq!(styled(plain, 0.0).quads, styled(plain, 0.4).quads);
}

#[test]
fn a_pattern_is_one_quad_however_large_and_its_fade_survives_clipping() {
    let mut d = DrawList::default();
    d.checker(Rect::new(0.0, 0.0, 1000.0, 500.0), theme::GREEN, [1.0, 0.0]);
    d.dotted(Rect::new(0.0, 0.0, 1000.0, 2.0), theme::MUTED);
    d.hatch(Rect::new(0.0, 0.0, 50.0, 50.0), theme::MUTED);
    assert_eq!(d.quads.len(), 3);
    d.quads.clear();
    d.clipped(Rect::new(500.0, 0.0, 500.0, 500.0), |d| d.checker(Rect::new(0.0, 0.0, 1000.0, 500.0), theme::GREEN, [1.0, 0.0]));
    assert_eq!(d.quads[0].uv[2..], [0.5, 0.0]);
}

#[test]
fn only_a_filled_stage_has_a_plate_behind_its_number() {
    let black_boxes = |fill: f32| {
        let mut d = DrawList::default();
        d.strip(&font(), Rect::new(0.0, 0.0, 200.0, 34.0), |_| fill, 1, Some(0));
        d.quads.iter().filter(|q| q.color == theme::BLACK).count()
    };
    assert_eq!(black_boxes(0.0), 1, "just the block itself, so the sweep shows behind the number");
    assert_eq!(black_boxes(1.0), 2, "a green number needs a plate to stand out from the green fill");
}

#[test]
fn text_is_centred_by_its_visible_letters() {
    let real = assets::testing::repo_file("build/neutral/fonts/Jersey10.ttf.tapn").map(|b| ui::FontMetrics::from_font(&assets::font::Font::load(&b).unwrap()).unwrap());
    for f in [Some(font()), real].into_iter().flatten() {
        for (text, mult) in [("BACK", 1), ("STAGE 3", 2), ("UPGRADE CAR", 1), ("3.42 S", 4)] {
            let r = Rect::new(40.0, 40.0, 331.0, 87.0);
            let mut d = DrawList::default();
            d.text_in(&f, text, r, mult, theme::INK);
            let b = bounds(&d);
            let (left, right, top, bottom) = (b[0] - r.x, r.right() - b[2], b[1] - r.y, r.bottom() - b[3]);
            assert!((left - right).abs() <= 1.0 && (top - bottom).abs() <= 1.0, "{text} x{mult}: {left} {right} {top} {bottom}");
        }
    }
}

#[test]
fn a_tag_is_dark_text_on_a_light_box_and_nothing_beside_it() {
    let mut d = DrawList::default();
    let r = d.tag(&font(), "Route", 10.0, 20.0, theme::INK);
    assert_eq!(d.quads[0].rect, [r.x, r.y, r.w, r.h]);
    assert_eq!(d.quads[0].color, theme::INK);
    assert!(d.quads[1..].iter().all(|q| q.color == theme::BLACK));
}

#[test]
fn stretch_logic() {
    use ui::stretch::*;
    assert_eq!(logical_size([1920, 1080], 1.0, 720.0), [1280, 720]);
    assert_eq!(logical_size([1920, 1080], 2.0, 720.0)[0], 640);
    assert_eq!(logical_size([100, 0], 1.0, 400.0), [400, 400]);
    assert_eq!(benchmark_window_size([720, 1280], true), [1280, 720]);
    assert_eq!(benchmark_window_size([720, 1280], false), [720, 1280]);
    assert_eq!(design_height_for([800, 600], false, 0, 0), 600.0);
    assert_eq!(design_height_for([800, 600], true, 360, 480), 360.0);
    assert_eq!(safe_insets([100, 100], [0, 0, 0, 0], [50, 50]), [[0.0; 2]; 2]);
    let i = safe_insets([2000, 1000], [100, 0, 1800, 1000], [1000, 500]);
    assert_eq!(i, [[50.0, 0.0], [50.0, 0.0]]);
    assert_eq!(safe_shift([1.0, 0.0], [10.0, 20.0], [30.0, 40.0]), [-30.0, 20.0]);
}

#[test]
fn attach_makes_buttons_focusable_and_grabs_first_on_the_next_update() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 3);
    let nav = Nav::attach(&mut t, root, Opts::default());
    assert_eq!(t.focus, None, "the grab waits for the next update");
    Nav::update(&mut t, nav);
    assert!(bs.iter().all(|&b| t.n(b).focus == Focus::All));
    assert_eq!(t.focus, Some(bs[0]));
}

#[test]
fn skip_nav_widgets_stay_unfocusable() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 2);
    t.m(bs[1]).skip_nav = true;
    attached(&mut t, root, Opts::default());
    assert_eq!(t.n(bs[1]).focus, Focus::None);
}

#[test]
fn attach_enables_scroll_follow_and_is_idempotent() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let s = t.add(Some(root), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    t.row_button(s, "A");
    let a = Nav::attach(&mut t, root, Opts::default());
    assert!(matches!(t.n(s).kind, Kind::Scroll { follow_focus: true, .. }));
    let b = Nav::attach(&mut t, root, back());
    assert_eq!(a, b);
    assert_eq!(t.navs.len(), 1);
    assert!(t.navs[b].has_back);
}

#[test]
fn directions_move_the_cursor_and_stop_at_the_ends() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 3);
    let nav = attached(&mut t, root, Opts::default());
    assert_eq!(Nav::handle(&mut t, nav, Action::Up), Outcome::Ignored);
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(bs[1]));
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(bs[2]));
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Ignored);
    assert_eq!(t.focus, Some(bs[2]));
}

#[test]
fn disabled_and_hidden_rows_are_stepped_over() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 3);
    let nav = attached(&mut t, root, Opts::default());
    if let Kind::Button { disabled, .. } = &mut t.m(bs[1]).kind {
        *disabled = true;
    }
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(bs[2]));
    t.focus = Some(bs[0]);
    t.set_visible(bs[2], false);
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Ignored);
}

#[test]
fn explicit_rows_give_a_grid() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 5);
    let order = vec![vec![bs[0], bs[1]], vec![bs[2]], vec![bs[3], bs[4]]];
    let nav = attached(&mut t, root, Opts { order, ..Default::default() });
    assert_eq!(Nav::handle(&mut t, nav, Action::Right), Outcome::Moved(bs[1]));
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(bs[2]), "a shorter row takes the nearest column");
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(bs[3]));
    assert_eq!(Nav::handle(&mut t, nav, Action::Right), Outcome::Moved(bs[4]));
    assert_eq!(Nav::handle(&mut t, nav, Action::Up), Outcome::Moved(bs[2]));
}

#[test]
fn back_is_reported_only_when_the_page_has_a_handler_and_is_on_screen() {
    let mut t = Tree::new();
    let (root, _) = column(&mut t, 2);
    let nav = attached(&mut t, root, back());
    assert_eq!(Nav::handle(&mut t, nav, Action::Back), Outcome::Back);
    t.set_visible(root, false);
    assert_eq!(Nav::handle(&mut t, nav, Action::Back), Outcome::Ignored, "a hidden page does not consume back");

    let mut t = Tree::new();
    let (root, _) = column(&mut t, 2);
    let nav = attached(&mut t, root, Opts::default());
    assert_eq!(Nav::handle(&mut t, nav, Action::Back), Outcome::Ignored, "no handler leaves back to the host");
}

#[test]
fn accept_activates_the_focused_button_but_not_a_disabled_one() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 2);
    let nav = attached(&mut t, root, Opts::default());
    assert_eq!(Nav::handle(&mut t, nav, Action::Accept), Outcome::Activated(bs[0]));
    if let Kind::Button { disabled, .. } = &mut t.m(bs[0]).kind {
        *disabled = true;
    }
    assert_eq!(Nav::handle(&mut t, nav, Action::Accept), Outcome::Ignored);
}

#[test]
fn a_two_way_slider_fills_in_whole_blocks_from_its_middle() {
    for w in [240.0, 637.0, 800.0] {
        for value in [-0.6, 0.6] {
            let mut t = Tree::new();
            let root = page(&mut t);
            t.add(Some(root), Kind::Slider { value, min: -1.0, max: 1.0, step: 0.0, editable: true });
            t.full_rect(t.n(root).children[0]);
            t.layout(root, Rect::new(0.0, 0.0, w, 40.0), &font());
            let mut out = DrawList::default();
            paint(&t, root, &font(), &mut out);
            let blocks: Vec<_> = out.quads.iter().filter(|q| q.uv[0] == -6.0).collect();
            let [track, fill] = blocks[..] else { panic!("a track and its fill") };
            let [_, pitch, on, origin] = fill.uv;
            assert_eq!(track.uv, fill.uv, "both follow the same blocks");
            let middle = if value > 0.0 { fill.rect[0] } else { fill.rect[0] + fill.rect[2] };
            let into = (middle - origin).rem_euclid(pitch);
            assert!(into >= on || into == 0.0, "width {w}, value {value}: the fill starts {into} px into a block {on} px wide");
        }
    }
}

#[test]
fn left_right_on_a_slider_adjusts_it_and_up_down_leave_it() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    let s = t.add(Some(v), Kind::Slider { value: 0.5, min: 0.0, max: 1.0, step: 0.0, editable: true });
    t.m(s).min = [100.0, 20.0];
    let b = t.row_button(v, "BACK");
    let nav = attached(&mut t, root, Opts::default());
    assert_eq!(t.focus, Some(s));
    assert_eq!(Nav::handle(&mut t, nav, Action::Right), Outcome::Adjusted(s, 0.55));
    for _ in 0..40 {
        Nav::handle(&mut t, nav, Action::Left);
    }
    assert!(matches!(t.n(s).kind, Kind::Slider { value, .. } if value == 0.0), "clamped at the minimum");
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(b));
}

fn slider_page(value: f32, min: f32, max: f32, step: f32) -> (Tree, usize, NodeId) {
    let mut t = Tree::new();
    let root = page(&mut t);
    let s = t.add(Some(root), Kind::Slider { value, min, max, step, editable: true });
    let nav = attached(&mut t, root, Opts::default());
    (t, nav, s)
}

#[test]
fn a_press_past_the_end_of_a_slider_changes_nothing() {
    for (value, action) in [(1.0, Action::Right), (-1.0, Action::Left)] {
        let (mut t, nav, _) = slider_page(value, -1.0, 1.0, 0.05);
        assert_eq!(Nav::handle(&mut t, nav, action), Outcome::Ignored);
    }
}

#[test]
fn a_slider_stepped_to_its_end_and_back_returns_to_exactly_where_it_was() {
    for (reach, step) in [(1.0, 0.05), (0.2, 0.01), (0.3, 0.01)] {
        let (mut t, nav, s) = slider_page(0.0, -reach, reach, step);
        let presses = (0..100).take_while(|_| Nav::handle(&mut t, nav, Action::Right) != Outcome::Ignored).count();
        assert_eq!(presses, (reach / step).round() as usize);
        for _ in 0..presses {
            Nav::handle(&mut t, nav, Action::Left);
        }
        assert!(matches!(t.n(s).kind, Kind::Slider { value, .. } if value == 0.0), "reach {reach}, step {step}");
    }
}

#[test]
fn a_slider_that_starts_between_two_stops_steps_onto_a_stop() {
    for (action, stop) in [(Action::Right, 0.4), (Action::Left, 0.3)] {
        let (mut t, nav, s) = slider_page(0.3464, 0.0, 1.0, 0.05);
        assert_eq!(Nav::handle(&mut t, nav, action), Outcome::Adjusted(s, stop));
    }
}

#[test]
fn a_page_behind_a_modal_is_deaf_and_the_modal_is_not() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 3);
    let nav = attached(&mut t, root, back());
    assert!(!input_blocked(&t, root));

    let modal = page(&mut t);
    let ok = t.row_button(modal, "OK");
    let modal_nav = attached(&mut t, modal, back());
    t.focus = Some(bs[0]);
    t.modals.push(modal);

    assert!(input_blocked(&t, root), "a page behind an open modal ignores menu input");
    assert!(!input_blocked(&t, ok) && !input_blocked(&t, modal), "the modal's own widgets keep theirs");
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Ignored);
    assert_eq!(Nav::handle(&mut t, nav, Action::Back), Outcome::Ignored);
    assert_eq!(t.focus, Some(bs[0]), "the cursor stays behind the modal");

    t.focus = Some(ok);
    assert_eq!(Nav::handle(&mut t, modal_nav, Action::Back), Outcome::Back);

    t.queue_free(modal);
    assert!(!input_blocked(&t, root), "a modal on its way out no longer blocks");
}

#[test]
fn back_on_a_text_field_stops_typing_first_then_leaves() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    let f = t.add(Some(v), Kind::TextField { text: String::new(), hint: "" });
    t.m(f).min = [100.0, 20.0];
    let b = t.row_button(v, "NEXT");
    let nav = attached(&mut t, root, back());
    assert_eq!(Nav::handle(&mut t, nav, Action::Accept), Outcome::StartedTyping(f));
    assert!(input_blocked(&t, root), "blocked while the player is typing");
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Ignored);
    assert_eq!(Nav::handle(&mut t, nav, Action::Back), Outcome::StoppedTyping(f));
    assert_eq!(t.focus, Some(f), "the cursor stays on the field");
    assert_eq!(Nav::handle(&mut t, nav, Action::Back), Outcome::Back, "a second Back, merely resting on the field, leaves");
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Moved(b));
}

#[test]
fn an_empty_card_list_hands_the_opening_cursor_to_back() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 2);
    let cards = t.add(Some(root), Kind::Control);
    let nav = attached(&mut t, root, Opts { first: Some(cards), ..Default::default() });
    assert_eq!(t.navs[nav].first, Some(bs[0]));
    assert_eq!(t.focus, Some(bs[0]));
}

#[test]
fn showing_a_page_again_regrabs_its_first_widget() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 2);
    let nav = attached(&mut t, root, Opts::default());
    t.focus = Some(bs[1]);
    t.set_visible(root, false);
    assert_eq!(t.focus, None, "hiding the page drops the cursor");
    Nav::update(&mut t, nav);
    assert_eq!(t.focus, None);
    t.set_visible(root, true);
    Nav::update(&mut t, nav);
    assert_eq!(t.focus, Some(bs[0]));
}

#[test]
fn a_page_in_a_hidden_layer_is_off_screen_but_in_the_control_chain() {
    let mut t = Tree::new();
    let layer = t.add(None, Kind::Layer);
    let root = t.add(Some(layer), Kind::Control);
    let b = t.row_button(root, "A");
    t.set_visible(layer, false);
    assert!(t.control_visible(b) && !t.on_screen(b));
    let nav = Nav::attach(&mut t, root, Opts { no_grab: true, ..Default::default() });
    Nav::update(&mut t, nav);
    assert_eq!(t.focus, None, "no_grab keeps a parked page from stealing the cursor");
    assert_eq!(Nav::handle(&mut t, nav, Action::Down), Outcome::Ignored);
}

#[test]
fn moving_onto_a_row_below_the_fold_scrolls_it_into_view() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let s = t.add(Some(root), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    t.full_rect(s);
    let v = t.add(Some(s), Kind::VBox { sep: 0.0 });
    let bs: Vec<NodeId> = (0..10).map(|_| {
        let b = t.row_button(v, "X");
        t.m(b).min = [10.0, 30.0];
        b
    }).collect();
    let nav = Nav::attach(&mut t, root, Opts::default());
    t.layout(root, Rect::new(0.0, 0.0, 100.0, 100.0), &font());
    Nav::update(&mut t, nav);
    for _ in 0..5 {
        Nav::handle(&mut t, nav, Action::Down);
        if std::mem::take(&mut t.dirty_layout) {
            t.layout(root, Rect::new(0.0, 0.0, 100.0, 100.0), &font());
        }
    }
    let r = t.n(bs[5]).rect;
    assert!(r.y >= 0.0 && r.bottom() <= 100.0, "the focused row is inside the viewport: {r:?}");
}

#[test]
fn walking_a_scrolled_page_shows_what_the_cursor_cannot_rest_on() {
    let area = Rect::new(0.0, 0.0, 200.0, 100.0);
    let mut t = Tree::new();
    let root = page(&mut t);
    let s = t.add(Some(root), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    t.full_rect(s);
    let v = t.add(Some(s), Kind::VBox { sep: 0.0 });
    let heading = t.label(v, "heading", Role::Ink);
    let mut panels = vec![];
    for i in 0..8 {
        let panel = t.add(Some(v), Kind::Panel);
        t.m(panel).style = Some(theme::panel_box(1.0, 6));
        let b = t.row_button(panel, "X");
        t.m(b).min = [10.0, 24.0];
        if let Kind::Button { disabled, .. } = &mut t.m(b).kind {
            *disabled = i == 7;
        }
        panels.push(panel);
    }
    let nav = Nav::attach(&mut t, root, Opts::default());
    t.layout(root, area, &font());
    Nav::update(&mut t, nav);
    t.layout(root, area, &font());
    let shown = |t: &Tree, id: NodeId| t.n(id).rect.y >= 0.0 && t.n(id).rect.bottom() <= area.h;
    assert!(shown(&t, heading), "a page opens with its heading in view");
    for (i, &panel) in panels[..7].iter().enumerate() {
        assert!(shown(&t, panel), "the whole row {i} is in view, not only its button: {:?}", t.n(panel).rect);
        Nav::handle(&mut t, nav, Action::Down);
        t.layout(root, area, &font());
    }
    assert!(shown(&t, panels[7]), "the last row shows, though it is disabled");
    for _ in 0..7 {
        Nav::handle(&mut t, nav, Action::Up);
        t.layout(root, area, &font());
    }
    assert!(shown(&t, heading), "going back to the first row brings the heading back");
}

#[test]
fn the_focused_row_stays_in_view_when_the_text_round_it_is_taller_than_the_page() {
    let area = Rect::new(0.0, 0.0, 200.0, 100.0);
    let mut t = Tree::new();
    let root = page(&mut t);
    let s = t.add(Some(root), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    t.full_rect(s);
    let v = t.add(Some(s), Kind::VBox { sep: 0.0 });
    let mut rows = vec![];
    for _ in 0..3 {
        let gap = t.add(Some(v), Kind::Control);
        t.m(gap).min = [10.0, 250.0];
        let b = t.row_button(v, "X");
        t.m(b).min = [10.0, 30.0];
        rows.push(b);
    }
    let nav = Nav::attach(&mut t, root, Opts::default());
    t.layout(root, area, &font());
    Nav::update(&mut t, nav);
    t.layout(root, area, &font());
    for (at, action) in [(0, Action::Down), (1, Action::Down), (2, Action::Up), (1, Action::Up), (0, Action::Up)] {
        let r = t.n(rows[at]).rect;
        assert!(r.y >= 0.0 && r.bottom() <= area.h, "row {at}: {r:?}");
        Nav::handle(&mut t, nav, action);
        t.layout(root, area, &font());
    }
}

#[test]
fn anchors_grow_and_full_rect() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let c = t.add(Some(root), Kind::Control);
    {
        let n = t.m(c);
        n.anchors = [1.0, 1.0, 1.0, 1.0];
        n.offsets = [-10.0, -10.0, 0.0, 0.0];
        n.min = [30.0, 20.0];
        n.grow = [Grow::Begin, Grow::Both];
    }
    t.layout(root, Rect::new(0.0, 0.0, 200.0, 100.0), &font());
    assert_eq!(t.n(c).rect, Rect::new(170.0, 85.0, 30.0, 20.0));
}

fn build_list(t: &mut Tree) -> NodeId {
    let (root, bs) = column(t, 4);
    t.title(root, "list");
    Nav::attach(t, root, Opts { first: Some(bs[1]), has_back: true, ..Default::default() });
    root
}

fn build_settings(t: &mut Tree) -> NodeId {
    let root = page(t);
    let v = t.add(Some(root), Kind::VBox { sep: 4.0 });
    let s = t.add(Some(v), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
    let inner = t.add(Some(s), Kind::VBox { sep: 0.0 });
    for _ in 0..3 {
        let sl = t.add(Some(inner), Kind::Slider { value: 0.5, min: 0.0, max: 1.0, step: 0.1, editable: true });
        t.m(sl).min = [100.0, 20.0];
    }
    let field = t.add(Some(inner), Kind::TextField { text: String::new(), hint: "" });
    t.m(field).min = [100.0, 20.0];
    let row = t.add(Some(v), Kind::HBox { sep: 4.0 });
    let a = t.button(row, "apply");
    let b = t.button(row, "back");
    Nav::attach(t, root, Opts { has_back: true, order: vec![vec![a, b]], ..Default::default() });
    root
}

fn build_grid(t: &mut Tree) -> NodeId {
    let (root, bs) = column(t, 4);
    Nav::attach(t, root, Opts { has_back: true, order: vec![vec![bs[0], bs[1]], vec![bs[2], bs[3]]], ..Default::default() });
    root
}

#[test]
fn every_registered_page_is_navigable() {
    let pages = [
        PageDef { id: "list", build: build_list },
        PageDef { id: "grid", build: build_grid },
    ];
    assert_eq!(verify_pages(&pages, &font()), Vec::<String>::new());
}

#[test]
fn the_harness_flags_a_page_that_leaves_a_widget_unreachable() {
    let pages = [PageDef { id: "settings", build: build_settings }];
    let problems = verify_pages(&pages, &font());
    assert!(problems.iter().any(|p| p.contains("cannot be reached")), "sliders left out of the explicit order are reported: {problems:?}");
}

#[test]
fn the_harness_flags_a_page_with_no_nav() {
    fn bare(t: &mut Tree) -> NodeId {
        column(t, 1).0
    }
    assert_eq!(verify_pages(&[PageDef { id: "bare", build: bare }], &font()), vec!["bare: no nav attached".to_string()]);
}

#[test]
fn first_focusable_skips_dying_hidden_and_disabled() {
    let mut t = Tree::new();
    let (root, bs) = column(&mut t, 4);
    t.queue_free(bs[0]);
    t.set_visible(bs[1], false);
    if let Kind::Button { disabled, .. } = &mut t.m(bs[2]).kind {
        *disabled = true;
    }
    let nav = Nav::attach(&mut t, root, Opts::default());
    assert_eq!(first_focusable(&t, root), Some(bs[3]));
    assert!(check_navigable(&mut t, nav).is_empty());
}

#[test]
fn a_dimmed_node_fades_everything_it_draws() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let p = t.add(Some(root), Kind::Panel);
    t.m(p).min = [60.0, 60.0];
    t.m(p).h_align = Align::Begin;
    t.m(p).v_align = Align::Begin;
    let draw = |t: &mut Tree, alpha: f32| {
        t.m(p).alpha = alpha;
        t.layout(root, Rect::new(0.0, 0.0, 200.0, 100.0), &font());
        let mut d = DrawList::default();
        paint(t, root, &font(), &mut d);
        d.quads
    };
    let (full, half) = (draw(&mut t, 1.0), draw(&mut t, 0.5));
    assert!(!full.is_empty() && full.len() == half.len());
    assert!(full.iter().zip(&half).all(|(f, h)| h.color[3] == f.color[3] * 0.5));
}

#[test]
fn a_button_is_its_text_plus_the_button_boxs_margins_unless_its_min_is_larger() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    let b = t.row_button(v, "HELLO WORLD");
    let m = theme::btn_box(theme::BLACK, false).min_size();
    let f = font();
    assert_eq!(t.min_size(b, &f), [f.width("HELLO WORLD", theme::BODY) + m[0], f.height(theme::BODY) + m[1]]);
    t.m(b).min = [1000.0, 1.0];
    assert_eq!(t.min_size(b, &f), [1000.0, f.height(theme::BODY) + m[1]]);
    assert_eq!(theme::default_button_box(true, false).min_size(), m, "every button state has the same margins, so focus never resizes a row");
    assert_eq!(theme::default_button_box(false, true).min_size(), m);
}

#[test]
fn a_wrapped_button_draws_the_lines_it_was_sized_for_inside_its_margins() {
    let f = font();
    let m = theme::btn_box(theme::BLACK, false);
    let mut t = Tree::new();
    let root = page(&mut t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    t.full_rect(v);
    let b = t.row_button(v, "PRESS A KEY");
    t.m(b).wrap_text = true;
    let area = Rect::new(0.0, 0.0, f.width("PRESS A KEY", theme::BODY) + 2.0, 300.0);
    t.layout(root, area, &f);
    t.layout(root, area, &f);
    let r = t.n(b).rect;
    assert_eq!(r.h, 2.0 * f.height(theme::BODY) + m.min_size()[1], "the text only fits beside the margins on two lines");
    let mut list = DrawList::default();
    paint(&t, b, &f, &mut list);
    let text: Vec<_> = list.quads.iter().filter(|q| q.uv[0] >= 0.0 && q.color == theme::INK).collect();
    assert!(!text.is_empty());
    for q in &text {
        assert!(q.rect[0] >= r.x + m.margin[0] && q.rect[0] + q.rect[2] <= r.right() - m.margin[2], "{:?} runs into the margins of {r:?}", q.rect);
    }
}

#[test]
fn a_wrapping_label_has_no_minimum_width_and_grows_taller_as_it_narrows() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    t.full_rect(v);
    let l = t.label(v, "one two three four five six seven eight", Role::Ink);
    if let Kind::Label { wrap, .. } = &mut t.m(l).kind {
        *wrap = true;
    }
    let f = font();
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 600.0), &f);
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 600.0), &f);
    let wide = t.min_size(l, &f);
    assert_eq!(wide[0], 0.0, "a wrapping label never forces its parent wider");
    t.layout(root, Rect::new(0.0, 0.0, 120.0, 600.0), &f);
    t.layout(root, Rect::new(0.0, 0.0, 120.0, 600.0), &f);
    let narrow = t.min_size(l, &f);
    assert!(narrow[1] > wide[1]);
    assert_eq!(narrow[1], (f.height(theme::BODY) + theme::LINE_SPACING) * f.wrap("one two three four five six seven eight", theme::BODY, 120.0).len() as f32 - theme::LINE_SPACING);
}

#[test]
fn a_trailing_space_that_does_not_fit_does_not_add_a_blank_line() {
    let f = font();
    let fits = f.width("hello", theme::BODY);
    assert_eq!(f.wrap("hello ", theme::BODY, fits), vec!["hello ".to_string()]);
}

#[test]
fn a_scroll_reserves_its_scrollbar_only_when_the_content_overflows() {
    let f = font();
    let build = |rows: usize| {
        let mut t = Tree::new();
        let root = page(&mut t);
        let s = t.add(Some(root), Kind::Scroll { follow_focus: false, scroll_y: 0.0 });
        t.full_rect(s);
        let v = t.add(Some(s), Kind::VBox { sep: 0.0 });
        for _ in 0..rows {
            let b = t.row_button(v, "X");
            t.m(b).min = [10.0, 30.0];
        }
        t.layout(root, Rect::new(0.0, 0.0, 200.0, 100.0), &f);
        (t.n(v).rect, t.min_size(s, &f))
    };
    let (fits, _) = build(2);
    let (overflows, min) = build(10);
    assert_eq!(fits.w, 200.0);
    assert_eq!(overflows.w, 200.0 - ui::layout::SCROLLBAR_W);
    assert_eq!(min[1], 0.0, "a scroll container never asks its parent for its content's height");
}

#[test]
fn text_quads_sit_on_whole_pixels() {
    let mut list = DrawList::default();
    let f = font();
    for mult in [1, 2, 3] {
        list.text(&f, "ODD", 10.4, 20.6, mult, theme::INK);
        list.shadowed_text(&f, "ODD", 7.5, 3.25, mult, theme::INK);
    }
    assert!(!list.quads.is_empty());
    for q in &list.quads {
        assert!(q.rect.iter().all(|v| v.fract() == 0.0), "{:?}", q.rect);
    }

    let mut t = Tree::new();
    let root = page(&mut t);
    let l = t.add(Some(root), Kind::Label { text: "ODD".into(), mult: 1, wrap: false, center: true });
    t.m(l).min = [51.0, 17.0];
    t.layout(root, Rect::new(0.0, 0.0, 101.0, 77.0), &font());
    let mut list = DrawList::default();
    paint(&t, root, &f, &mut list);
    assert!(list.quads.iter().all(|q| q.rect.iter().all(|v| v.fract() == 0.0)));
}

#[test]
fn ui_frame_is_an_integer_device_scale() {
    for h in [1u32, 400, 719, 720, 1080, 1170, 1440, 2160] {
        for w in [100u32, 1001, 1921, 2880] {
            let (screen, exact, n) = ui::stretch::pixel_frame([w, h], 720.0);
            assert!(n >= 1);
            assert!(screen[0] <= exact[0] && exact[0] - screen[0] < 1.0);
            assert_eq!(exact[1] * n as f32, h.max(1) as f32, "a UI pixel is exactly n device pixels");
            assert_eq!((exact[0] * n as f32).round(), w as f32);
        }
    }
}

mod car_preview {
    use super::*;
    use ui::{PREVIEW_CELLS, PREVIEW_PX};

    fn painted(ids: &[String], ready: &[&str]) -> DrawList {
        painted_at(PREVIEW_PX, ids, ready)
    }

    fn painted_at(px: f32, ids: &[String], ready: &[&str]) -> DrawList {
        let mut t = Tree::default();
        let root = page(&mut t);
        let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
        t.full_rect(v);
        for id in ids {
            let n = t.add(Some(v), Kind::CarPreview { id: id.clone(), px });
            t.m(n).min = [200.0, 150.0];
        }
        t.layout(root, Rect::new(0.0, 0.0, 400.0, 2000.0), &font());
        let mut out = DrawList::default();
        out.preview_ready = ready.iter().map(|s| s.to_string()).collect();
        paint(&t, root, &font(), &mut out);
        out
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_ready_car_draws_its_strip_cell_and_an_unready_one_does_not() {
        let out = painted(&strs(&["a", "b"]), &["b"]);
        let previews: Vec<_> = out.quads.iter().filter(|q| q.uv[0] == -4.0).collect();
        assert_eq!(previews.len(), 1);
        assert_eq!(previews[0].uv[1], PREVIEW_PX);
        assert_eq!(previews[0].rect[2], PREVIEW_PX);
    }

    #[test]
    fn a_smaller_preview_is_drawn_from_cells_of_its_own_size() {
        let out = painted_at(100.0, &strs(&["a", "b"]), &["a", "b"]);
        assert_eq!(out.preview_px, 100.0);
        let cells: Vec<_> = out.quads.iter().filter(|q| q.uv[0] == -4.0).map(|q| (q.uv[1], q.rect[2], q.uv[2])).collect();
        assert_eq!(cells, vec![(0.0, 100.0, 1.0), (100.0, 100.0, 1.0)]);
    }

    #[test]
    fn cells_follow_paint_order_and_repeat_ids_share_one() {
        let out = painted(&strs(&["a", "b", "a"]), &["a", "b"]);
        assert_eq!(out.preview_cells, strs(&["a", "b"]));
        let cells: Vec<f32> = out.quads.iter().filter(|q| q.uv[0] == -4.0).map(|q| q.uv[1]).collect();
        assert_eq!(cells, vec![0.0, PREVIEW_PX, 0.0]);
    }

    #[test]
    fn every_cell_stays_on_the_sheet_and_none_overlap_at_any_size() {
        for px in [120.0, PREVIEW_PX, 313.0, ui::PREVIEW_SHEET[1]] {
            let mut out = DrawList::default();
            out.preview_px = px;
            for i in 0..PREVIEW_CELLS {
                out.car_preview_big(&format!("c{i}"), [0.0, 0.0], 1.0, [1.0; 4]);
            }
            let spots = out.preview_spots();
            assert!(spots.len() >= 2);
            for (i, a) in spots.iter().enumerate() {
                assert!(a[0] + px <= ui::PREVIEW_SHEET[0] && a[1] + px <= ui::PREVIEW_SHEET[1], "{px}: {a:?}");
                assert!(spots[..i].iter().all(|b| (a[0] - b[0]).abs() >= px || (a[1] - b[1]).abs() >= px), "{px}: {a:?}");
            }
        }
    }

    #[test]
    fn the_strip_holds_a_fixed_number_of_cars() {
        let ids: Vec<String> = (0..PREVIEW_CELLS + 3).map(|i| format!("c{i}")).collect();
        let ready: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        let out = painted(&ids, &ready);
        assert_eq!(out.preview_cells.len(), PREVIEW_CELLS);
        assert_eq!(out.quads.iter().filter(|q| q.uv[0] == -4.0).count(), PREVIEW_CELLS);
    }
}

#[test]
fn a_triangle_fills_its_rows_and_nothing_outside_its_corners() {
    let mut out = DrawList::default();
    out.triangle([[10.0, 0.0], [20.0, 10.0], [0.0, 10.0]], [1.0; 4]);
    assert_eq!(out.quads.len(), 10);
    let widths: Vec<f32> = out.quads.iter().map(|q| q.rect[2]).collect();
    assert!(widths.windows(2).all(|w| w[0] < w[1]));
    assert!(out.quads.iter().all(|q| q.rect[0] >= 0.0 && q.rect[0] + q.rect[2] <= 20.0 && q.rect[3] == 1.0));
}

#[test]
fn a_texts_shadow_fades_with_it() {
    let mut out = ui::DrawList::default();
    out.shadowed_text(&font(), "a", 0.0, 0.0, 1, [1.0, 1.0, 1.0, 0.0]);
    assert!(out.quads.iter().all(|q| q.color[3] == 0.0));
}

#[test]
fn a_backdrop_bleeds_to_the_screen_edges_while_content_stays_in_the_safe_area() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let dim = t.add(Some(root), Kind::ColorRect);
    t.full_rect(dim);
    let content = t.add(Some(root), Kind::VBox { sep: 0.0 });
    t.full_rect(content);
    let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let safe = Rect::new(50.0, 0.0, 1180.0, 700.0);
    t.layout(root, safe, &font());
    t.bleed_backdrops(root, screen);
    let (d, c) = (t.n(dim).rect, t.n(content).rect);
    assert_eq!((d.x, d.y, d.w, d.h), (0.0, 0.0, 1280.0, 720.0));
    assert_eq!((c.x, c.w), (50.0, 1180.0));
}

#[test]
fn a_button_lays_its_children_inside_its_margins() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let v = t.add(Some(root), Kind::VBox { sep: 0.0 });
    let b = t.add(Some(v), Kind::Button { text: String::new(), disabled: false, mult: theme::BODY });
    t.m(b).min = [300.0, 128.0];
    let col = t.add(Some(b), Kind::VBox { sep: 4.0 });
    let icon = t.add(Some(col), Kind::Control);
    t.m(icon).min = [40.0, 40.0];
    let label = t.title(col, "REPAIR");
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 300.0), &font());
    let m = theme::btn_box(theme::BLACK, false).margin;
    let br = t.n(b).rect;
    let inner = Rect::new(br.x + m[0], br.y + m[1], br.w - m[0] - m[2], br.h - m[1] - m[3]);
    for k in [col, icon, label] {
        let r = t.n(k).rect;
        assert!(r.w > 0.0 && r.h > 0.0, "child {k:?} was not laid out");
        assert!(r.x >= inner.x && r.right() <= inner.right() && r.y >= inner.y && r.bottom() <= inner.bottom(), "child {k:?} {r:?} leaves {inner:?}");
    }
    assert_eq!(t.n(icon).rect.h, 40.0);
}

#[test]
fn a_button_is_never_narrower_than_the_children_it_holds() {
    let mut t = Tree::new();
    let root = page(&mut t);
    let h = t.add(Some(root), Kind::HBox { sep: 0.0 });
    let b = t.add(Some(h), Kind::Button { text: String::new(), disabled: false, mult: theme::BODY });
    let label = t.title(b, "START STAGE 4 NOW");
    t.layout(root, Rect::new(0.0, 0.0, 400.0, 300.0), &font());
    let m = theme::btn_box(theme::BLACK, false).margin;
    let lw = t.n(label).rect.w;
    assert!(t.n(b).rect.w >= lw + m[0] + m[2], "button {:?} is narrower than its label {lw}", t.n(b).rect);
}


fn label(t: &mut Tree, parent: NodeId, text: &str) -> NodeId {
    t.label(parent, text, Role::Ink)
}

#[test]
fn a_flow_puts_what_does_not_fit_on_the_next_line() {
    let mut t = Tree::new();
    let root = t.add(None, Kind::VBox { sep: 0.0 });
    let flow = t.add(Some(root), Kind::Flow { sep: 10.0, dots: false, clear_corner: false });
    let (a, b) = (label(&mut t, flow, "Weight"), label(&mut t, flow, "A longer note"));
    for (w, one_line) in [(400.0, true), (150.0, false)] {
        for _ in 0..3 {
            t.layout(root, Rect::new(0.0, 0.0, w, 200.0), &font());
        }
        assert_eq!(t.n(a).rect.y == t.n(b).rect.y, one_line, "at {w}");
        assert!(t.n(b).rect.right() <= w && t.n(b).rect.bottom() <= t.n(flow).rect.bottom());
    }
}

#[test]
fn a_title_stays_clear_of_the_money_and_drops_below_it_when_narrow() {
    let mut t = Tree::new();
    t.corner = [200.0, 50.0];
    let root = t.add(None, Kind::VBox { sep: 0.0 });
    let flow = t.add(Some(root), Kind::Flow { sep: 10.0, dots: false, clear_corner: true });
    let title = label(&mut t, flow, "A title that is quite long");
    for w in [1280.0, 700.0, 400.0] {
        for _ in 0..3 {
            t.layout(root, Rect::new(0.0, 0.0, w, 300.0), &font());
        }
        let r = t.n(title).rect;
        assert!(r.right() <= w - 200.0 || r.y >= 50.0, "{r:?} at {w}");
        assert!(r.right() <= w);
    }
}

#[test]
fn a_split_sits_side_by_side_until_it_is_too_narrow() {
    let mut t = Tree::new();
    let root = t.add(None, Kind::VBox { sep: 0.0 });
    let split = t.add(Some(root), Kind::Split { sep: 16.0, stack_below: 500.0 });
    t.m(split).v_expand = true;
    let kids: Vec<_> = (0..2).map(|_| t.add(Some(split), Kind::Panel)).collect();
    for &k in &kids {
        t.m(k).h_expand = true;
        t.m(k).v_expand = true;
    }
    for (w, beside) in [(800.0, true), (400.0, false)] {
        for _ in 0..3 {
            t.layout(root, Rect::new(0.0, 0.0, w, 300.0), &font());
        }
        let (a, b) = (t.n(kids[0]).rect, t.n(kids[1]).rect);
        assert_eq!(a.y == b.y, beside);
        assert!(a.intersect(&b).w * a.intersect(&b).h == 0.0);
    }
}

#[test]
fn an_empty_text_field_shows_its_hint_until_something_is_typed() {
    let font = ui::text::test_font(8.0);
    let glyphs = |text: &str, hint: &'static str| {
        let mut t = Tree::new();
        let root = page(&mut t);
        let f = t.add(Some(root), Kind::TextField { text: text.into(), hint });
        t.m(f).min = [300.0, 40.0];
        t.layout(root, ui::Rect::new(0.0, 0.0, 400.0, 300.0), &font);
        let mut out = ui::DrawList::default();
        ui::draw::paint(&t, root, &font, &mut out);
        out.quads.iter().filter(|q| q.uv[0] >= 0.0).map(|q| (q.uv, q.color)).collect::<Vec<_>>()
    };
    assert!(glyphs("", "").is_empty());
    let hinted = glyphs("", "Email");
    assert!(hinted.iter().any(|(_, c)| *c == ui::theme::MUTED), "the hint is dimmer than typed text");
    assert_eq!(glyphs("A", "Email"), glyphs("A", ""), "typing replaces the hint");
}

#[test]
fn a_text_longer_than_its_field_stays_inside_and_shows_its_end_while_typing() {
    let font = ui::text::test_font(8.0);
    let (width, margin) = (200.0, theme::btn_box(theme::BLACK, false).margin);
    let shown = |text: &str, editing: bool| {
        let mut t = Tree::new();
        let root = page(&mut t);
        let f = t.add(Some(root), Kind::TextField { text: text.into(), hint: "" });
        t.m(f).min = [width, 40.0];
        t.layout(root, Rect::new(0.0, 0.0, 400.0, 300.0), &font);
        (t.focus, t.editing) = (Some(f), editing);
        let mut out = DrawList::default();
        paint(&t, root, &font, &mut out);
        let r = t.n(f).rect;
        assert_eq!(r.w, width);
        for q in out.quads.iter().filter(|q| q.uv[0] >= 0.0) {
            assert!(q.rect[0] >= r.x + margin[0] && q.rect[0] + q.rect[2] <= r.right() - margin[2], "{:?} spills out of {r:?}", q.rect);
        }
        (ui::draw::field_text_x(&t, f, &font) - r.x, r.w)
    };
    let link = "https://example.com/sign-in?code=".repeat(4);
    assert_eq!(shown("short", true).0, margin[0]);
    assert_eq!(shown(&link, false).0, margin[0], "at rest it reads from its start");
    let (x, w) = shown(&link, true);
    let caret = x + font.width(&link, theme::BODY);
    assert!(caret <= w - margin[2] && caret > w - margin[2] - 8.0, "the caret at {caret} is just inside the right margin");
}

#[test]
fn the_theme_colours_come_from_the_game_config() {
    let config = config::Config::defaults();
    let color = |name: &str| config.get(name).unwrap().as_list().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect::<Vec<_>>();
    assert_eq!(color("ui_color_panel_dim"), theme::PANEL_DIM);
    assert_eq!(color("ui_color_ink"), theme::role_color(Role::Ink));
    assert_eq!(color("ui_color_player_blue"), theme::PLAYERS[0]);
}

#[test]
fn an_upright_phone_keeps_a_frame_at_least_360_wide() {
    for window in [[1080u32, 2400], [1170, 2532], [828, 1792], [750, 1334], [1440, 3200]] {
        let (screen, _, _) = ui::stretch::pixel_frame(window, 720.0);
        assert!(screen[0] >= 360.0, "{window:?} gives {screen:?}");
    }
    assert_eq!(ui::stretch::pixel_frame([2532, 1170], 720.0).2, 2, "a phone on its side is scaled by its height as before");
}
