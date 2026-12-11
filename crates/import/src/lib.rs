//! The asset importer: turns the project's source art (PNG/JPG/WebP/SVG, GLB/glTF, TTF, OGG) into the neutral `.tapn` files the game reads, with the settings `assets.json` gives each.

pub mod car;
pub mod font;
pub mod mesh;
pub mod out;
pub mod run;
pub mod scene;
pub mod settings;
pub mod svg;
pub mod texture;
