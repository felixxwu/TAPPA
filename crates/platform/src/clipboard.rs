//! Plain-text clipboard: arboard on desktop, `navigator.clipboard` on web, `ClipboardManager` (JNI) on Android, `UIPasteboard` on iOS.

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn set_text(text: &str) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub fn get_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

// Web reads are async and permission-gated: `get_text` starts one and `take_pasted` returns its result on a later frame.
#[cfg(target_arch = "wasm32")]
pub fn set_text(text: &str) -> bool {
    use wasm_bindgen::JsValue;
    let Some((clip, f)) = web_clipboard("writeText") else { return false };
    f.call1(&clip, &JsValue::from_str(text)).is_ok()
}

#[cfg(target_arch = "wasm32")]
fn web_clipboard(method: &str) -> Option<(wasm_bindgen::JsValue, js_sys::Function)> {
    use wasm_bindgen::{JsCast, JsValue};
    let get = |o: &JsValue, k: &str| js_sys::Reflect::get(o, &JsValue::from_str(k)).ok();
    let clip = get(&web_sys::window()?.navigator(), "clipboard").filter(|c| !c.is_undefined())?;
    let f = get(&clip, method)?.dyn_into::<js_sys::Function>().ok()?;
    Some((clip, f))
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PASTED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Always `None` on web; call it from a key press and collect the text with `take_pasted`.
#[cfg(target_arch = "wasm32")]
pub fn get_text() -> Option<String> {
    use wasm_bindgen::JsCast;
    let (clip, f) = web_clipboard("readText")?;
    let promise = f.call0(&clip).ok()?.dyn_into::<js_sys::Promise>().ok()?;
    wasm_bindgen_futures::spawn_local(async move {
        if let Some(text) = wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|v| v.as_string()) {
            PASTED.with(|p| *p.borrow_mut() = Some(text));
        }
    });
    None
}

/// Text a web `get_text` read has delivered since the last call; always `None` off the web.
pub fn take_pasted() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    return PASTED.with(|p| p.borrow_mut().take());
    #[cfg(not(target_arch = "wasm32"))]
    None
}

#[cfg(target_os = "android")]
pub fn set_text(text: &str) -> bool {
    android(|env, _, manager| {
        let label = env.new_string("tappa")?;
        let body = env.new_string(text)?;
        let clip = env.call_static_method("android/content/ClipData", "newPlainText", "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;", &[(&label).into(), (&body).into()])?.l()?;
        env.call_method(manager, "setPrimaryClip", "(Landroid/content/ClipData;)V", &[(&clip).into()])?;
        Ok(())
    })
    .is_some()
}

#[cfg(target_os = "android")]
pub fn get_text() -> Option<String> {
    android(|env, activity, manager| {
        let clip = env.call_method(manager, "getPrimaryClip", "()Landroid/content/ClipData;", &[])?.l()?;
        if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? < 1 {
            return Ok(String::new());
        }
        let item = env.call_method(&clip, "getItemAt", "(I)Landroid/content/ClipData$Item;", &[0.into()])?.l()?;
        let chars = env.call_method(&item, "coerceToText", "(Landroid/content/Context;)Ljava/lang/CharSequence;", &[activity.into()])?.l()?;
        let text = env.call_method(&chars, "toString", "()Ljava/lang/String;", &[])?.l()?;
        Ok(env.get_string(&text.into())?.into())
    })
    .filter(|t| !t.is_empty())
}

/// Runs `f` with the JNI env, the activity and its `ClipboardManager`; a Java exception becomes `None`.
#[cfg(target_os = "android")]
fn android<T>(f: impl FnOnce(&mut jni::JNIEnv, &jni::objects::JObject, &jni::objects::JObject) -> jni::errors::Result<T>) -> Option<T> {
    use jni::objects::JObject;
    let ctx = ndk_context::android_context();
    // SAFETY: android-activity filled `ndk_context` with the live JavaVM and Activity references.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    let result = (|| {
        let name = env.new_string("clipboard")?;
        let manager = env.call_method(&activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?.l()?;
        f(&mut env, &activity, &manager)
    })();
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok()
}

#[cfg(target_os = "ios")]
pub fn set_text(text: &str) -> bool {
    use objc2::{msg_send, runtime::{AnyClass, AnyObject}};
    use objc2_foundation::NSString;
    let Some(class) = AnyClass::get("UIPasteboard") else { return false };
    unsafe {
        let pasteboard: *mut AnyObject = msg_send![class, generalPasteboard];
        let _: () = msg_send![pasteboard, setString: &*NSString::from_str(text)];
    }
    true
}

#[cfg(target_os = "ios")]
pub fn get_text() -> Option<String> {
    use objc2::{msg_send_id, rc::Retained, runtime::{AnyClass, AnyObject}};
    use objc2_foundation::NSString;
    let class = AnyClass::get("UIPasteboard")?;
    unsafe {
        let pasteboard: *mut AnyObject = objc2::msg_send![class, generalPasteboard];
        let text: Option<Retained<NSString>> = msg_send_id![pasteboard, string];
        text.map(|t| t.to_string())
    }
}
