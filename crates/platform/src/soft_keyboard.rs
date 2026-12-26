//! The phone's on-screen keyboard: shown and hidden on Android, and on the web through an invisible text box the browser types into.

#[cfg(target_arch = "wasm32")]
use crate::input::DeviceEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Email,
    Code,
}

#[derive(Default)]
pub struct Agreed {
    text: Option<String>,
}

impl Agreed {
    pub fn typed(&mut self, text: &str) {
        self.text = Some(text.into());
    }

    pub fn must_rewrite(&mut self, game: &str) -> bool {
        let stale = self.text.as_deref() != Some(game);
        if stale {
            self.typed(game);
        }
        stale
    }
}

#[cfg(target_os = "android")]
pub fn show(want: Option<(TextKind, &str)>) {
    let Some(app) = crate::window::ANDROID_APP.get() else { return };
    if want.is_some() {
        app.show_soft_input(true);
    } else {
        app.hide_soft_input(true);
    }
}

#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
pub fn show(_: Option<(TextKind, &str)>) {}

#[cfg(not(target_arch = "wasm32"))]
pub fn keep_text(_: &str) {}

#[cfg(target_arch = "wasm32")]
#[derive(Default)]
struct Web {
    call: Option<js_sys::Function>,
    agreed: Agreed,
    heard: Vec<DeviceEvent>,
    up: bool,
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static WEB: std::cell::RefCell<Web> = std::cell::RefCell::default();
}

#[cfg(target_arch = "wasm32")]
pub fn is_up() -> bool {
    WEB.with_borrow(|w| w.up)
}

#[cfg(target_arch = "wasm32")]
pub fn drain(out: &mut Vec<DeviceEvent>) {
    WEB.with_borrow_mut(|w| out.append(&mut w.heard));
}

#[cfg(target_arch = "wasm32")]
pub fn show(want: Option<(TextKind, &str)>) {
    use wasm_bindgen::JsValue;
    let call = WEB.with_borrow_mut(|w| {
        w.up = want.is_some();
        w.heard.clear();
        w.agreed = Agreed::default();
        if let Some((_, text)) = want {
            w.agreed.typed(text);
        }
        w.call.get_or_insert_with(text_box).clone()
    });
    let kind = want.map_or(JsValue::NULL, |(k, _)| JsValue::from_str(if k == TextKind::Email { "email" } else { "code" }));
    let _ = call.call2(&JsValue::NULL, &kind, &JsValue::from_str(want.map_or("", |(_, t)| t)));
}

#[cfg(target_arch = "wasm32")]
pub fn keep_text(text: &str) {
    use wasm_bindgen::JsValue;
    let call = WEB.with_borrow_mut(|w| (w.up && w.heard.is_empty() && w.agreed.must_rewrite(text)).then(|| w.call.clone()).flatten());
    if let Some(call) = call {
        let _ = call.call2(&JsValue::NULL, &JsValue::UNDEFINED, &JsValue::from_str(text));
    }
}

#[cfg(target_arch = "wasm32")]
fn text_box() -> js_sys::Function {
    use wasm_bindgen::{closure::Closure, JsCast, JsValue};
    let heard = Closure::<dyn FnMut(String, String)>::new(|what: String, text: String| {
        WEB.with_borrow_mut(|w| {
            w.agreed.typed(&text);
            w.heard.push(DeviceEvent::SoftText(text));
            match what.as_str() {
                "Enter" => w.heard.push(DeviceEvent::SoftDone),
                "Escape" => w.heard.push(DeviceEvent::SoftCancel),
                _ => {}
            }
        });
    });
    let make = js_sys::Function::new_with_args("heard", include_str!("soft_keyboard.js"));
    let call = make.call1(&JsValue::NULL, heard.as_ref()).ok().and_then(|f| f.dyn_into().ok()).unwrap_or_else(|| js_sys::Function::new_no_args(""));
    heard.forget();
    call
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browsers_text_is_rewritten_only_when_the_game_holds_something_else() {
        let mut a = Agreed::default();
        assert!(a.must_rewrite("old"), "nothing agreed yet");
        assert!(!a.must_rewrite("old"));
        a.typed("older");
        assert!(!a.must_rewrite("older"), "typing never fights the player's caret");
        assert!(a.must_rewrite("pasted in game"));
    }
}
