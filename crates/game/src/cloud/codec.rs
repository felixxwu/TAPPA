//! Firebase endpoints and the Firestore REST value encoding (`firebase_config.gd`, `firestore_codec.gd`).

use serde_json::{json, Map, Value};

pub const PROJECT_ID: &str = "tapparally";
pub const API_KEY: &str = "AIzaSyBbW4_34pecs85ffo7k5-gyo6KuwGyNVEs";
pub const WEB_GAME_URL: &str = "https://tappa.felixwu.me/";
pub const SIGN_IN_LANDING_URL: &str = "https://tappa.felixwu.me/sign-in";
pub const APP_ID: &str = "tappa.game";
pub const AUTH_EMULATOR_ENV: &str = "FIREBASE_AUTH_EMULATOR_HOST";
pub const FIRESTORE_EMULATOR_ENV: &str = "FIRESTORE_EMULATOR_HOST";

#[derive(Clone)]
pub struct Config {
    pub auth_emulator: Option<String>,
    pub firestore_emulator: Option<String>,
    pub web: bool,
    /// `std::env::consts::OS`: "macos", "windows", "linux", "android", "ios".
    pub os: String,
    /// Signed Play Store / App Store builds, the only ones whose links open the app.
    pub store_build: bool,
    /// The Firebase Hosting domain that serves the app-link files.
    pub link_domain: String,
}

impl Config {
    pub fn new(web: bool, os: &str, store_build: bool) -> Config {
        Config { auth_emulator: None, firestore_emulator: None, web, os: os.into(), store_build, link_domain: format!("{PROJECT_ID}.web.app") }
    }

    /// Points at the local emulators when the same environment variables as the Godot build are set.
    pub fn with_emulators_from_env(mut self) -> Config {
        let host = |k: &str| std::env::var(k).ok().filter(|h| !h.is_empty());
        self.auth_emulator = host(AUTH_EMULATOR_ENV);
        self.firestore_emulator = host(FIRESTORE_EMULATOR_ENV);
        self
    }

    fn auth_base(&self, path: &str) -> String {
        match &self.auth_emulator {
            Some(h) => format!("http://{h}/{path}"),
            None => format!("https://{path}"),
        }
    }

    pub fn identity(&self, method: &str) -> String {
        format!("{}/accounts:{method}?key={API_KEY}", self.auth_base("identitytoolkit.googleapis.com/v1"))
    }

    pub fn token_url(&self) -> String {
        format!("{}?key={API_KEY}", self.auth_base("securetoken.googleapis.com/v1/token"))
    }

    pub fn user_doc(&self, uid: &str) -> String {
        let base = match &self.firestore_emulator {
            Some(h) => format!("http://{h}/v1"),
            None => "https://firestore.googleapis.com/v1".to_string(),
        };
        format!("{base}/projects/{PROJECT_ID}/databases/(default)/documents/users/{uid}")
    }

    pub fn sign_in_continue_url(&self, for_paste: bool) -> &'static str {
        if self.web && !for_paste {
            WEB_GAME_URL
        } else {
            SIGN_IN_LANDING_URL
        }
    }

    pub fn device_tag(&self) -> String {
        if self.web { "web".into() } else { self.os.to_lowercase() }
    }

    /// The `sendOobCode` body. Store builds add the Hosting domain and app id so the emailed link opens the app; everywhere else the landing page shows a code to paste.
    pub fn sign_in_link_body(&self, address: &str, for_paste: bool) -> Value {
        let mut body = json!({"requestType": "EMAIL_SIGNIN", "email": address, "continueUrl": self.sign_in_continue_url(for_paste), "canHandleCodeInApp": true});
        let app_link = self.store_build && !for_paste && !self.web;
        if let (true, Some(m)) = (app_link, body.as_object_mut()) {
            match self.os.as_str() {
                "ios" => m.insert("iOSBundleId".into(), json!(APP_ID)),
                "android" => m.insert("androidPackageName".into(), json!(APP_ID)),
                _ => None,
            };
            if matches!(self.os.as_str(), "ios" | "android") {
                m.insert("linkDomain".into(), json!(self.link_domain));
            }
        }
        body
    }
}

pub fn string_value(text: &str) -> Value {
    json!({"stringValue": text})
}

pub fn int_value(n: i64) -> Value {
    json!({"integerValue": n.to_string()})
}

pub enum Field<'a> {
    Str(&'a str),
    Int(i64),
}

pub fn document(values: &[(&str, Field)]) -> Value {
    let fields: Map<String, Value> = values.iter().map(|(k, v)| (k.to_string(), match v { Field::Str(s) => string_value(s), Field::Int(n) => int_value(*n) })).collect();
    json!({"fields": fields})
}

pub fn fields_of(doc: &Value) -> Map<String, Value> {
    doc.get("fields").and_then(Value::as_object).cloned().unwrap_or_default()
}

pub fn string_field(fields: &Map<String, Value>, key: &str) -> String {
    fields.get(key).and_then(|w| w.get("stringValue")).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn int_field(fields: &Map<String, Value>, key: &str) -> i64 {
    fields.get(key).and_then(|w| w.get("integerValue")).and_then(Value::as_str).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

pub fn update_mask(field_paths: &[&str]) -> String {
    field_paths.iter().enumerate().map(|(i, f)| format!("{}updateMask.fieldPaths={f}", if i == 0 { "?" } else { "&" })).collect()
}
