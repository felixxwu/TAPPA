//! Puts a picture where the player can find it: the Pictures folder natively, a browser download on web.

fn file_name(unix_s: f64) -> String {
    format!("rally_{}.png", (unix_s * 1000.0) as u64)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save(png: &[u8]) -> Result<String, String> {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    let dir = std::path::PathBuf::from(home).join("Pictures").join("Rally Photos");
    let file = dir.join(file_name(crate::unix_s()));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, png)).map_err(|e| e.to_string())?;
    Ok(file.display().to_string())
}

#[cfg(target_arch = "wasm32")]
pub fn save(png: &[u8]) -> Result<String, String> {
    use wasm_bindgen::{JsCast, JsValue};
    let name = file_name(crate::unix_s());
    let download = || -> Result<(), JsValue> {
        let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
        let kind = web_sys::BlobPropertyBag::new();
        kind.set_type("image/png");
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&js_sys::Array::of1(&js_sys::Uint8Array::from(png)), &kind)?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)?;
        let link: web_sys::HtmlAnchorElement = document.create_element("a")?.unchecked_into();
        link.set_href(&url);
        link.set_download(&name);
        link.click();
        wasm_bindgen_futures::spawn_local(async move {
            crate::sleep_ms(KEEP_FOR_DOWNLOAD_MS).await;
            let _ = web_sys::Url::revoke_object_url(&url);
        });
        Ok(())
    };
    download().map_err(|e| format!("{e:?}"))?;
    Ok(name)
}

#[cfg(target_arch = "wasm32")]
const KEEP_FOR_DOWNLOAD_MS: u32 = 60_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pictures_in_the_same_second_do_not_overwrite_each_other() {
        assert_ne!(file_name(1_700_000_000.1), file_name(1_700_000_000.6));
    }
}
