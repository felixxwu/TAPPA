//! Named text blobs that survive restarts: files in the app data folder natively, `localStorage` on web.

#[cfg(not(target_arch = "wasm32"))]
pub struct Storage(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Storage {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Self {
        Storage(dir.into())
    }

    pub fn get(&self, key: &str) -> Option<String> {
        match std::fs::read_to_string(self.0.join(key)) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                eprintln!("could not read {key}: {e}");
                None
            }
        }
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let err = |e: std::io::Error| format!("{key}: {e}");
        std::fs::create_dir_all(&self.0).map_err(err)?;
        let tmp = self.0.join(format!("{key}.tmp"));
        std::fs::write(&tmp, value).map_err(err)?;
        let target = self.0.join(key);
        if target.exists() && self.get(key).is_none() {
            std::fs::rename(&target, self.0.join(format!("{key}.unreadable.bak"))).map_err(err)?;
        }
        std::fs::rename(&tmp, target).map_err(err)
    }

    pub fn remove(&self, key: &str) {
        if let Err(e) = std::fs::remove_file(self.0.join(key)) {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("could not remove {key}: {e}");
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub struct Storage;

#[cfg(target_arch = "wasm32")]
impl Storage {
    pub fn new(_dir: impl Into<std::path::PathBuf>) -> Self {
        Storage
    }

    fn local() -> Result<web_sys::Storage, String> {
        web_sys::window().ok_or("no window")?.local_storage().map_err(|e| format!("{e:?}"))?.ok_or("no localStorage".into())
    }

    pub fn get(&self, key: &str) -> Option<String> {
        Self::local().ok()?.get_item(key).ok()?
    }

    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        Self::local()?.set_item(key, value).map_err(|e| format!("{key}: {e:?}"))
    }

    pub fn remove(&self, key: &str) {
        if let Ok(s) = Self::local() {
            let _ = s.remove_item(key);
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub fn save_dir() -> std::path::PathBuf {
    std::path::PathBuf::new()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_dir() -> std::path::PathBuf {
    let env = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    let home = env("HOME").or_else(|| env("USERPROFILE")).unwrap_or_else(|| ".".into());
    let base = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Godot")
    } else if cfg!(windows) {
        env("APPDATA").unwrap_or(home).join("Godot")
    } else {
        env("XDG_DATA_HOME").unwrap_or(home.join(".local/share")).join("godot")
    };
    base.join("app_userdata/TAPPA")
}

pub fn take_page_query() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsValue;
        let Some(window) = web_sys::window() else { return String::new() };
        let query = js_sys::Reflect::get(&window, &JsValue::from_str("location")).and_then(|l| js_sys::Reflect::get(&l, &JsValue::from_str("search"))).ok().and_then(|v| v.as_string()).unwrap_or_default();
        if !query.is_empty() {
            let _ = js_sys::eval("history.replaceState(null, '', location.pathname)");
        }
        query
    }
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}

pub fn take_launch_link() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        use jni::objects::{JObject, JString};
        let ctx = ndk_context::android_context();
        // SAFETY: android-activity filled `ndk_context` with the live JavaVM and Activity references.
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
        let read = (|| -> jni::errors::Result<Option<String>> {
            let intent = env.call_method(&activity, "getIntent", "()Landroid/content/Intent;", &[])?.l()?;
            if intent.is_null() {
                return Ok(None);
            }
            let data = env.call_method(&intent, "getDataString", "()Ljava/lang/String;", &[])?.l()?;
            if data.is_null() {
                return Ok(None);
            }
            let url: String = env.get_string(&JString::from(data))?.into();
            env.call_method(&intent, "setData", "(Landroid/net/Uri;)Landroid/content/Intent;", &[(&JObject::null()).into()])?;
            Ok(Some(url))
        })();
        if read.is_err() {
            let _ = env.exception_clear();
        }
        read.ok().flatten()
    }
    #[cfg(not(target_os = "android"))]
    None
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn save_dir_keeps_the_old_app_userdata_folder() {
        assert!(save_dir().ends_with("app_userdata/TAPPA"));
        assert_eq!(take_page_query(), "");
        assert_eq!(take_launch_link(), None);
    }

    #[test]
    fn a_save_that_cannot_be_read_is_kept_when_a_new_one_replaces_it() {
        let dir = std::env::temp_dir().join(format!("platform_storage_unreadable_{}", std::process::id()));
        let s = Storage::new(&dir);
        s.set("profile.json", "old").unwrap();
        std::fs::write(dir.join("profile.json"), [0xff, 0xfe, 1]).unwrap();
        assert_eq!(s.get("profile.json"), None);
        s.set("profile.json", "new").unwrap();
        assert_eq!(s.get("profile.json").as_deref(), Some("new"));
        assert_eq!(std::fs::read(dir.join("profile.json.unreadable.bak")).unwrap(), [0xff, 0xfe, 1]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn round_trip_overwrite_remove() {
        let dir = std::env::temp_dir().join(format!("platform_storage_{}", std::process::id()));
        let s = Storage::new(&dir);
        assert_eq!(s.get("profile.json"), None);
        s.set("profile.json", "a").unwrap();
        s.set("profile.json", "b").unwrap();
        assert_eq!(s.get("profile.json").as_deref(), Some("b"));
        assert!(!dir.join("profile.json.tmp").exists());
        s.remove("profile.json");
        assert_eq!(s.get("profile.json"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
