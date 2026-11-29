//! Named text blobs that survive restarts: files in the app data folder natively, `localStorage` on web.

#[cfg(not(target_arch = "wasm32"))]
pub struct Storage(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Storage {
    pub fn new(dir: impl Into<std::path::PathBuf>) -> Self {
        Storage(dir.into())
    }

    pub fn get(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(key)).ok()
    }

    // Writes a temp file then renames it, so a crash never leaves a half-written key.
    pub fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let err = |e: std::io::Error| format!("{key}: {e}");
        std::fs::create_dir_all(&self.0).map_err(err)?;
        let tmp = self.0.join(format!("{key}.tmp"));
        std::fs::write(&tmp, value).map_err(err)?;
        std::fs::rename(&tmp, self.0.join(key)).map_err(err)
    }

    pub fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.0.join(key));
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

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
