//! Where the game reports a problem it carries on from: stderr, or wherever the app sends it, since a browser drops stderr.

use std::sync::OnceLock;

static WARNINGS_TO: OnceLock<fn(&str)> = OnceLock::new();

pub fn send_warnings_to(sink: fn(&str)) {
    let _ = WARNINGS_TO.set(sink);
}

pub(crate) fn warn(message: &str) {
    match WARNINGS_TO.get() {
        Some(sink) => sink(message),
        None => eprintln!("{message}"),
    }
}

#[cfg(test)]
mod tests {
    use crate::save::Store;
    use std::sync::Mutex;

    struct FullStore;

    impl Store for FullStore {
        fn get(&self, _key: &str) -> Option<String> {
            None
        }
        fn set(&self, _key: &str, _value: &str) -> Result<(), String> {
            Err("storage is full".into())
        }
        fn remove(&self, _key: &str) {}
    }

    #[test]
    fn a_save_that_fails_is_reported_where_the_app_sends_warnings() {
        static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        super::send_warnings_to(|m| SEEN.lock().unwrap().push(m.into()));
        let mut profile = crate::Profile::default();
        profile.save_disabled = false;
        profile.save_now(&FullStore);
        assert!(SEEN.lock().unwrap().iter().any(|m| m.contains("storage is full")));
    }
}
