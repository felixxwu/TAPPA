//! Menu pages as plain data: a layout tree, theme, focus and navigation, and a quad list for the renderer to draw.

pub mod draw;
pub mod layout;
pub mod nav;
pub mod number;
pub mod stretch;
pub mod text;
pub mod theme;

pub use draw::{paint, photo_spot, DrawList, Quad, PHOTOS, PHOTO_PX, PREVIEW_CELLS, PREVIEW_PX, PREVIEW_SHEET};
pub use layout::{Kind, Node, NodeId, Rect, Tree, Vec2};
pub use nav::{Action, Nav, Opts, Outcome};
pub use text::FontMetrics;
