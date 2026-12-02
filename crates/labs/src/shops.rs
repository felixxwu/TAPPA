//! Shops and rally start lines for the labs and the editor: the game's own generators flattened into arrays for three.js.
//! Sign text is not drawn here: `texts` lists where each label goes, and the page paints it.

use models::prims::Text;
use models::shops::{self, Options as ShopOptions};
use models::start_lines::{self, Options as LineOptions};
use models::Mesh;
use serde_json::json;
use wasm_bindgen::prelude::*;

/// One shop or start line: triangle arrays like `LabModel`, plus `texts` and `info` as JSON strings.
#[wasm_bindgen]
pub struct LabScenery {
    mesh: Mesh,
    texts: String,
    info: String,
}

#[wasm_bindgen]
impl LabScenery {
    #[wasm_bindgen(getter)]
    pub fn positions(&self) -> Vec<f32> {
        self.mesh.pos.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn normals(&self) -> Vec<f32> {
        self.mesh.nrm.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn uvs(&self) -> Vec<f32> {
        self.mesh.uv.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Vec<f32> {
        self.mesh.col.clone()
    }

    /// `[{text, color, w, h, p: [x, y, z], q: [x, y, z, w]}]`, the labels to draw.
    #[wasm_bindgen(getter)]
    pub fn texts(&self) -> String {
        self.texts.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn info(&self) -> String {
        self.info.clone()
    }
}

fn texts_json(texts: &[Text]) -> String {
    json!(texts.iter().map(|t| json!({ "text": t.text, "color": t.color, "w": t.w, "h": t.h, "p": t.p, "q": t.q })).collect::<Vec<_>>()).to_string()
}

/// `{palettes: [name], styles: [{id, label}]}` for the lab's drop-downs.
#[wasm_bindgen]
pub fn shop_catalogue() -> String {
    json!({
        "palettes": shops::PALETTES.iter().map(|p| p.0).collect::<Vec<_>>(),
        "styles": shops::STYLES.iter().map(|s| json!({ "id": s.0, "label": s.1 })).collect::<Vec<_>>(),
    })
    .to_string()
}

#[wasm_bindgen]
pub fn shop_default_sign(seed: u32) -> String {
    shops::default_sign(seed)
}

/// A shop from `seed`. `opts_json` is `{pal, size, sign, bunting, style, noPad}`, every key optional.
#[wasm_bindgen]
pub fn shop(seed: u32, opts_json: &str) -> LabScenery {
    let v: serde_json::Value = serde_json::from_str(opts_json).unwrap_or_default();
    let d = ShopOptions::default();
    let o = ShopOptions {
        pal: v["pal"].as_str().map_or(d.pal, str::to_string),
        size: v["size"].as_f64().unwrap_or(d.size),
        sign: v["sign"].as_str().unwrap_or("").to_string(),
        bunting: v["bunting"].as_bool().unwrap_or(d.bunting),
        style: v["style"].as_str().unwrap_or("").to_string(),
        no_pad: v["noPad"].as_bool().unwrap_or(false),
    };
    let s = shops::build(seed, &o);
    let info = json!({
        "style": s.info.style, "desc": s.info.desc, "sign": s.info.sign_style, "signText": s.sign, "fence": s.info.fence, "box": s.bounds,
        "padW": s.info.pad_w, "zBack": s.info.z_back, "zFront": s.info.z_front, "extL": s.info.ext_l, "extR": s.info.ext_r, "bd": s.info.bd, "wh": s.info.wh,
    });
    LabScenery { texts: texts_json(&s.texts), mesh: s.mesh, info: info.to_string() }
}

/// The seeds the game bakes, as the lab's default list.
#[wasm_bindgen]
pub fn start_line_seeds() -> Vec<u32> {
    start_lines::SEEDS.to_vec()
}

/// A start line from `seed`. `opts_json` is `{width, len, arch, event}`; `info.ads` has each sponsor's colours, font, emblem and tag so the page can paint adverts.
#[wasm_bindgen]
pub fn start_line(seed: u32, opts_json: &str) -> LabScenery {
    let v: serde_json::Value = serde_json::from_str(opts_json).unwrap_or_default();
    let o = LineOptions {
        width: v["width"].as_f64().unwrap_or(start_lines::WIDTH),
        len: v["len"].as_f64().unwrap_or(start_lines::LEN),
        arch: v["arch"].as_str().unwrap_or("").to_string(),
        event: v["event"].as_str().unwrap_or("").to_string(),
    };
    let s = start_lines::build(seed, &o);
    let ads: Vec<_> = s
        .ads
        .iter()
        .map(|a| json!({ "name": a.name, "bg": a.bg, "fg": a.fg, "ac": a.ac, "font": a.font, "emblem": a.emblem, "back": a.back, "tag": a.tag, "caps": a.caps }))
        .collect();
    let info = json!({ "event": s.event, "arch": s.arch, "side": if s.control_left { "left" } else { "right" }, "gazebos": s.gazebos, "outer": s.outer, "ads": ads });
    LabScenery { texts: texts_json(&s.texts), mesh: s.mesh, info: info.to_string() }
}
