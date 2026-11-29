//! Plain-text clipboard: arboard on desktop, `navigator.clipboard` on web, nothing on mobile (compile-only stub).

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn set_text(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn get_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

// Web reads are async and permission-gated, so only writing is offered there.
#[cfg(target_arch = "wasm32")]
pub fn set_text(text: &str) -> bool {
    use wasm_bindgen::{JsCast, JsValue};
    let get = |o: &JsValue, k: &str| js_sys::Reflect::get(o, &JsValue::from_str(k)).ok();
    let Some(w) = web_sys::window() else { return false };
    let Some(clip) = get(&w.navigator(), "clipboard").filter(|c| !c.is_undefined()) else { return false };
    let Some(f) = get(&clip, "writeText").and_then(|f| f.dyn_into::<js_sys::Function>().ok()) else { return false };
    f.call1(&clip, &JsValue::from_str(text)).is_ok()
}

#[cfg(target_arch = "wasm32")]
pub fn get_text() -> Option<String> {
    None
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn set_text(_text: &str) -> bool {
    false
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn get_text() -> Option<String> {
    None
}
