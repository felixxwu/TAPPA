//! The design system's palette, sizes and box styles: the one place that says how every page looks.

pub type Color = [f32; 4];

pub const BLACK: Color = [0.0, 0.0, 0.0, 1.0];
pub const PANEL_DIM: Color = [0.0, 0.0, 0.0, 0.7];
pub const MODAL_DIM: Color = [0.0, 0.0, 0.0, 0.7];
pub const SURFACE_HOVER: Color = [0.0904, 0.1174, 0.0849, 1.0];
pub const INK: Color = [0.9643, 0.9752, 0.8862, 1.0];
pub const INK_DIM: Color = [0.9643, 0.9752, 0.8862, 0.55];
pub const GREEN: Color = [0.3645, 0.8660, 0.3681, 1.0];
pub const GOLD: Color = [0.9981, 0.8160, 0.1639, 1.0];
pub const MONEY: Color = GOLD;
pub const ACCENT: Color = [0.45, 0.78, 1.0, 1.0];
pub const RED: Color = [0.8824, 0.2685, 0.2101, 1.0];
pub const MUTED: Color = [0.6016, 0.6664, 0.5261, 0.9];
pub const PLAYERS: [Color; 7] = [[0.08, 0.33, 1.0, 1.0], GOLD, [1.0, 0.16, 0.62, 1.0], INK, RED, [0.0, 0.72, 0.8, 1.0], [0.36, 0.14, 1.0, 1.0]];
pub const SHADOW: Color = [0.0, 0.0, 0.0, 0.95];
pub const LINE: Color = [0.2465, 0.2690, 0.2112, 1.0];

pub const UI_SCALE: f32 = 720.0 / 400.0;
pub const FONT_SIZE: i32 = (10.0 * UI_SCALE + 0.5) as i32;
pub const TITLE_FONT_SIZE: i32 = FONT_SIZE * 2;
pub const MENU_ROW_H: i32 = (30.0 * UI_SCALE + 0.5) as i32;
pub const BUTTON_MIN_W: i32 = (180.0 * UI_SCALE + 0.5) as i32;
pub const PANEL_PAD: i32 = (14.0 * UI_SCALE + 0.5) as i32;
pub const GAP_TIGHT: i32 = (6.0 * UI_SCALE + 0.5) as i32;
pub const GAP: i32 = (10.0 * UI_SCALE + 0.5) as i32;
pub const PAGE_BOTTOM_MARGIN: f32 = 48.0;
pub const SHADOW_OFFSET: i32 = (2.0 * UI_SCALE + 0.5) as i32;
pub const LINE_W: f32 = 2.0;
pub const HIGHLIGHT_LINE: f32 = 4.0;
pub const CORNER: f32 = 10.0;

pub const LINE_SPACING: f32 = 3.0;

pub fn px(authored: f32) -> i32 {
    (authored * UI_SCALE).round() as i32
}

pub const BODY: u32 = 1;
pub const TITLE: u32 = 2;

pub fn caps(text: &str) -> String {
    text.to_uppercase()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Ink,
    Dim,
    Green,
    Gold,
    Money,
    Accent,
    Red,
    Muted,
}

pub fn role_color(role: Role) -> Color {
    match role {
        Role::Ink => INK,
        Role::Dim => INK_DIM,
        Role::Green => GREEN,
        Role::Gold => GOLD,
        Role::Money => MONEY,
        Role::Accent => ACCENT,
        Role::Red => RED,
        Role::Muted => MUTED,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxStyle {
    pub bg: Color,
    pub outline: Option<Color>,
    pub edge: Option<Color>,
    pub underline: Option<(f32, Color)>,
    pub margin: [f32; 4],
}

impl BoxStyle {
    pub const EMPTY: BoxStyle = BoxStyle { bg: [0.0; 4], outline: None, edge: None, underline: None, margin: [0.0; 4] };

    pub fn min_size(&self) -> [f32; 2] {
        [self.margin[0] + self.margin[2], self.margin[1] + self.margin[3]]
    }
}

fn boxed(bg: Color, selected: bool, margin: [f32; 4]) -> BoxStyle {
    BoxStyle { bg, outline: (bg[3] > 0.0).then_some(LINE), underline: selected.then_some((HIGHLIGHT_LINE, GREEN)), margin, ..BoxStyle::EMPTY }
}

pub fn btn_box(bg: Color, selected: bool) -> BoxStyle {
    boxed(bg, selected, [px(14.0) as f32, px(4.0) as f32, px(14.0) as f32, px(4.0) as f32])
}

pub fn main_button_box(focused: bool) -> BoxStyle {
    BoxStyle { bg: GREEN, outline: None, underline: focused.then_some((HIGHLIGHT_LINE, INK)), ..btn_box(GREEN, false) }
}

pub fn panel_box(alpha: f32, pad: i32) -> BoxStyle {
    boxed([0.0, 0.0, 0.0, alpha], false, [pad as f32; 4])
}

pub fn mark_selected(selected: bool) -> (BoxStyle, Color) {
    (boxed(BLACK, selected, [px(10.0) as f32; 4]), if selected { GREEN } else { INK })
}

pub fn mark_panel_focused(focused: bool, pad: i32) -> BoxStyle {
    boxed(BLACK, focused, [pad as f32; 4])
}

pub fn row_box(focused: bool, margin: [f32; 4]) -> BoxStyle {
    BoxStyle { edge: Some(if focused { GREEN } else { LINE }), ..boxed(BLACK, focused, margin) }
}

pub fn default_button_box(focused: bool, disabled: bool) -> BoxStyle {
    btn_box(BLACK, focused && !disabled)
}
