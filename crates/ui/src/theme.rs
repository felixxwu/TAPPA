//! The design system's palette, sizes and box styles (`ui_theme.gd`): the one place that says how every page looks.

pub type Color = [f32; 4];

pub const BLACK: Color = [0.0, 0.0, 0.0, 1.0];
pub const PANEL_DIM: Color = [0.0, 0.0, 0.0, 0.6];
pub const MODAL_DIM: Color = [0.0, 0.0, 0.0, 0.7];
pub const SURFACE_HOVER: Color = [0.0904, 0.1174, 0.0849, 1.0];
pub const INK: Color = [0.9643, 0.9752, 0.8862, 1.0];
pub const INK_DIM: Color = [0.9643, 0.9752, 0.8862, 0.55];
pub const GREEN: Color = [0.3645, 0.8660, 0.3681, 1.0];
pub const GOLD: Color = [0.9981, 0.8160, 0.1639, 1.0];
pub const MONEY: Color = GOLD;
pub const LEVEL: Color = [0.45, 0.78, 1.0, 1.0];
pub const RED: Color = [0.8824, 0.2685, 0.2101, 1.0];
pub const MUTED: Color = [0.6016, 0.6664, 0.5261, 0.55];
pub const SHADOW: Color = [0.0, 0.0, 0.0, 0.95];
pub const CARD_SHADOW_COLOR: Color = [0.0, 0.0, 0.0, 0.2];

pub const UI_SCALE: f32 = 720.0 / 400.0;
pub const FONT_SIZE: i32 = (10.0 * UI_SCALE + 0.5) as i32;
pub const TITLE_FONT_SIZE: i32 = FONT_SIZE * 2;
pub const MENU_ROW_H: i32 = (30.0 * UI_SCALE + 0.5) as i32;
pub const BUTTON_MIN_W: i32 = (180.0 * UI_SCALE + 0.5) as i32;
pub const PANEL_PAD: i32 = (14.0 * UI_SCALE + 0.5) as i32;
pub const GAP_TIGHT: i32 = (6.0 * UI_SCALE + 0.5) as i32;
pub const GAP: i32 = (10.0 * UI_SCALE + 0.5) as i32;
pub const MARGIN: i32 = (24.0 * UI_SCALE + 0.5) as i32;
pub const SHADOW_OFFSET: i32 = (2.0 * UI_SCALE + 0.5) as i32;
pub const BODY_SCROLL_MARGIN: f32 = 32.0 * UI_SCALE;
const CARD_SHADOW_AUTHORED: f32 = 5.0;

/// Godot's default extra gap between the lines of a wrapped label.
pub const LINE_SPACING: f32 = 3.0;

/// Authored (400 px design height) pixels to this build's pixels.
pub fn px(authored: f32) -> i32 {
    (authored * UI_SCALE).round() as i32
}

/// The game's one text size is 18 px; text is drawn at a whole multiple of it, so a size is a multiplier (1 body, 2 title).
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
    Level,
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
        Role::Level => LEVEL,
        Role::Red => RED,
        Role::Muted => MUTED,
    }
}

/// `m:ss.cc`, or `negative_text` for a time below zero.
pub fn format_time(ms: i64, negative_text: &str) -> String {
    if ms < 0 {
        return negative_text.to_string();
    }
    let seconds = ms as f64 / 1000.0;
    let minutes = (seconds / 60.0) as i64;
    format!("{}:{:05.2}", minutes, seconds - minutes as f64 * 60.0)
}

/// A flat box: a fill, an optional bottom underline, content margins (left, top, right, bottom), and a hard drop shadow behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxStyle {
    pub bg: Color,
    pub underline: Option<(f32, Color)>,
    pub margin: [f32; 4],
    pub shadow: bool,
}

impl BoxStyle {
    pub const EMPTY: BoxStyle = BoxStyle { bg: [0.0; 4], underline: None, margin: [0.0; 4], shadow: false };

    /// A fully transparent box paints no shadow.
    pub fn casts_shadow(&self) -> bool {
        self.shadow && self.bg[3] > 0.0
    }

    pub fn min_size(&self) -> [f32; 2] {
        [self.margin[0] + self.margin[2], self.margin[1] + self.margin[3]]
    }
}

pub fn shadow_offset() -> f32 {
    px(CARD_SHADOW_AUTHORED) as f32
}

pub fn shadowed(b: BoxStyle) -> BoxStyle {
    BoxStyle { shadow: true, ..b }
}

pub fn btn_box(bg: Color, selected: bool) -> BoxStyle {
    BoxStyle {
        bg,
        underline: selected.then(|| (px(3.0) as f32, GREEN)),
        margin: [px(14.0) as f32, px(4.0) as f32, px(14.0) as f32, px(4.0) as f32],
        shadow: false,
    }
}

pub fn panel_box(alpha: f32, pad: i32) -> BoxStyle {
    BoxStyle { bg: [0.0, 0.0, 0.0, alpha], underline: None, margin: [pad as f32; 4], shadow: false }
}

pub fn card_shadow_box() -> BoxStyle {
    BoxStyle { bg: CARD_SHADOW_COLOR, ..BoxStyle::EMPTY }
}

/// The look of a menu row: green underline and text when selected, pure black when idle.
pub fn mark_selected(selected: bool) -> (BoxStyle, Color) {
    let b = BoxStyle {
        bg: if selected { SURFACE_HOVER } else { BLACK },
        underline: selected.then_some((3.0, GREEN)),
        margin: [10.0; 4],
        shadow: false,
    };
    (shadowed(b), if selected { GREEN } else { INK })
}

pub fn mark_panel_focused(focused: bool, pad: i32) -> BoxStyle {
    let b = BoxStyle {
        bg: if focused { SURFACE_HOVER } else { BLACK },
        underline: focused.then_some((3.0, GREEN)),
        margin: [pad as f32; 4],
        shadow: false,
    };
    shadowed(b)
}

/// The box a button gets in each state when the page didn't style it (`ui_theme.gd` -> `_shadow_button`).
pub fn default_button_box(focused: bool, disabled: bool) -> BoxStyle {
    shadowed(if disabled {
        btn_box([0.03, 0.03, 0.03, 0.9], false)
    } else if focused {
        btn_box(SURFACE_HOVER, true)
    } else {
        btn_box(BLACK, false)
    })
}

/// Height a body label's scroll area wants: its text height, but never more than what the panel leaves of a frame this tall.
pub fn fit_body_scroll(content_h: f32, frame_h: f32, panel_min_h: f32) -> f32 {
    let reserved = (panel_min_h - content_h).max(0.0);
    let max_h = (frame_h - reserved - BODY_SCROLL_MARGIN).max(40.0);
    content_h.min(max_h)
}
