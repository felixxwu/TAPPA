//! The sounds of `config/catalogue/sounds.json`, one-shots and layers, read once, and which of them the countdown calls for.

use config::{Catalogue, Value};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::LazyLock;
use synth::layer::LayerFrame;
use synth::shot::Shot;

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sound {
    Shot(Shot),
    Layer(LayerFrame),
}

static SOUNDS: LazyLock<Vec<(String, Sound)>> = LazyLock::new(|| read(&Catalogue::authored().sounds).expect("config/catalogue/sounds.json"));

pub fn read(rows: &[Value]) -> Result<Vec<(String, Sound)>, String> {
    let sound = |row: &Value| {
        let json = row.to_json();
        let read = RefCell::new(HashSet::from(["id".to_string()]));
        let id = json["id"].as_str().ok_or_else(|| format!("a sound has no id: {json}"))?;
        let number = |field: &str| {
            read.borrow_mut().insert(field.to_string());
            json.pointer(&format!("/{field}")).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32
        };
        let (shot, layer) = (Shot::read(number), LayerFrame::read(number));
        if let Some(field) = number_names(&json).into_iter().find(|f| !read.borrow().contains(f)) {
            return Err(format!("sound {id} has a field nothing reads: {field}"));
        }
        match (shot.gain != 0.0, layer.amp != 0.0) {
            (true, false) if shot.gain > 0.0 => Ok((id.to_string(), Sound::Shot(shot))),
            (false, true) if layer.amp > 0.0 && layer.hz > 0.0 && layer.q > 0.0 => Ok((id.to_string(), Sound::Layer(layer))),
            (false, true) => Err(format!("layer {id} needs an amp, hz and q above 0 to be heard")),
            (true, true) => Err(format!("sound {id} has both a gain and an amp, so it could be a shot or a layer")),
            _ => Err(format!("sound {id} needs a gain above 0, or an amp for a layer, to be heard")),
        }
    };
    rows.iter().map(sound).collect()
}

fn number_names(json: &serde_json::Value) -> Vec<String> {
    let parts = json["parts"].as_array().into_iter().flatten().enumerate().flat_map(|(i, part)| names(part, format!("parts/{i}/")));
    names(json, String::new()).into_iter().filter(|f| f != "parts").chain(parts).collect()
}

fn names(row: &serde_json::Value, within: String) -> Vec<String> {
    row.as_object().into_iter().flatten().map(|(k, _)| format!("{within}{k}")).collect()
}

pub fn shot(id: &str) -> Option<Shot> {
    match find(id)? {
        Sound::Shot(shot) => Some(*shot),
        Sound::Layer(_) => None,
    }
}

pub fn layer(id: &str) -> Option<LayerFrame> {
    match find(id)? {
        Sound::Layer(layer) => Some(*layer),
        Sound::Shot(_) => None,
    }
}

fn find(id: &str) -> Option<&'static Sound> {
    SOUNDS.iter().find(|s| s.0 == id).map(|s| &s.1)
}

pub fn countdown_sound(before_s: f64, after_s: f64, full_s: f64) -> Option<&'static str> {
    if before_s <= 0.0 {
        None
    } else if after_s <= 0.0 {
        Some("go")
    } else {
        (before_s == full_s || before_s.ceil() != after_s.ceil()).then_some("countdown")
    }
}
