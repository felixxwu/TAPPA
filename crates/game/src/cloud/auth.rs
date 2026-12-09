//! Email-link sign-in, token refresh and the stored session (`auth_service.gd`); calls Identity Toolkit over `Rest`.

use super::codec::Config;
use super::net::{form_encode, form_headers, json_headers, uri_decode, Clock, Rest};
use super::{Event, Events, Out};
use crate::save::Store;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const AUTH_KEY: &str = "auth.json";
/// Where the multiplayer guest session is kept, apart from the cloud-save account so a guest never syncs a save.
pub const GUEST_AUTH_KEY: &str = "guest_auth.json";
pub const REFRESH_MARGIN_SEC: f64 = 300.0;
pub const RECENT_SIGN_IN_SEC: f64 = 240.0;

#[derive(Default, Clone)]
pub struct Session {
    pub uid: String,
    pub email: String,
    pub id_token: String,
    pub refresh_token: String,
    pub expires_at: f64,
    pub pending_email: String,
    pub signed_in_at: f64,
}

pub struct Auth {
    pub s: RefCell<Session>,
    rest: Rc<Rest>,
    store: Rc<dyn Store>,
    cfg: Rc<Config>,
    clock: Clock,
    events: Events,
    /// Counts sign-outs so the manager can reset sync after one, whoever caused it.
    pub sign_outs: Cell<u64>,
    key: &'static str,
}

pub fn looks_like_email(a: &str) -> bool {
    a.find('@').is_some_and(|at| at > 0 && a[at..].find('.').is_some_and(|d| d > 1) && !a.ends_with('.'))
}

/// The code from a pasted link (its `oobCode=` value) or a bare code.
pub fn code_from(text: &str) -> String {
    let text = text.trim();
    match text.find("oobCode=") {
        None => text.to_string(),
        Some(at) => uri_decode(text[at + 8..].split('&').next().unwrap_or("").split('#').next().unwrap_or("")),
    }
}

impl Auth {
    pub fn new(rest: Rc<Rest>, store: Rc<dyn Store>, cfg: Rc<Config>, clock: Clock, events: Events) -> Auth {
        Auth { s: RefCell::default(), rest, store, cfg, clock, events, sign_outs: Cell::new(0), key: AUTH_KEY }
    }

    /// A separate session for multiplayer guests, stored under its own key.
    pub fn guest(rest: Rc<Rest>, store: Rc<dyn Store>, cfg: Rc<Config>, clock: Clock) -> Auth {
        Auth { key: GUEST_AUTH_KEY, ..Auth::new(rest, store, cfg, clock, Events::default()) }
    }

    pub fn is_signed_in(&self) -> bool {
        let s = self.s.borrow();
        !s.uid.is_empty() && !s.refresh_token.is_empty()
    }

    pub fn uid(&self) -> String {
        self.s.borrow().uid.clone()
    }

    pub fn id_token(&self) -> String {
        self.s.borrow().id_token.clone()
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// True when the id token can be sent as is, without a refresh first.
    pub fn token_fresh(&self) -> bool {
        let s = self.s.borrow();
        !s.id_token.is_empty() && self.clock.get() < s.expires_at - REFRESH_MARGIN_SEC
    }

    pub fn signed_in_recently(&self) -> bool {
        let at = self.s.borrow().signed_in_at;
        at > 0.0 && self.clock.get() - at < RECENT_SIGN_IN_SEC
    }

    pub async fn send_sign_in_link(&self, address: &str, for_paste: bool) -> Out {
        if !looks_like_email(address) {
            return Out::fail("That doesn't look like an email address.");
        }
        let r = self.rest.request_json("POST", &self.cfg.identity("sendOobCode"), json_headers(""), Some(self.cfg.sign_in_link_body(address, for_paste).to_string())).await;
        if !r.ok {
            return Out::fail(&message_for(&r.json, r.status, r.network));
        }
        self.s.borrow_mut().pending_email = address.to_string();
        self.write_credentials();
        Out::ok()
    }

    pub async fn sign_in_with_link(&self, code: &str, address: &str) -> Out {
        let oob = code_from(code);
        if oob.is_empty() {
            return Out::fail("Paste the code from the sign-in page.");
        }
        let address = if address.is_empty() { self.s.borrow().pending_email.clone() } else { address.to_string() };
        if !looks_like_email(&address) {
            return Out::fail("Enter the email address the link was sent to.");
        }
        let out = self.identity_call("signInWithEmailLink", json!({"email": address, "oobCode": oob, "returnSecureToken": true})).await;
        if out.ok && !self.s.borrow().pending_email.is_empty() {
            self.s.borrow_mut().pending_email.clear();
            self.write_credentials();
        }
        out
    }

    /// A guest account with a real uid and no email, for players who never signed in.
    pub async fn sign_in_anonymously(&self) -> Out {
        self.identity_call("signUp", json!({"returnSecureToken": true})).await
    }

    pub async fn delete_account(&self) -> Out {
        let fresh = self.ensure_fresh_token().await;
        if !fresh.ok {
            return fresh;
        }
        let body = json!({"idToken": self.id_token()}).to_string();
        let r = self.rest.request_json("POST", &self.cfg.identity("delete"), json_headers(""), Some(body)).await;
        if r.ok { Out::ok() } else { Out::fail(&message_for(&r.json, r.status, r.network)) }
    }

    pub async fn ensure_fresh_token(&self) -> Out {
        if !self.is_signed_in() {
            return Out::fail("Not signed in.");
        }
        if self.token_fresh() {
            return Out::ok();
        }
        self.refresh().await
    }

    pub async fn refresh(&self) -> Out {
        let token = self.s.borrow().refresh_token.clone();
        if token.is_empty() {
            return Out::fail("Not signed in.");
        }
        let body = form_encode(&[("grant_type", "refresh_token"), ("refresh_token", &token)]);
        let r = self.rest.request_json("POST", &self.cfg.token_url(), form_headers(), Some(body)).await;
        if r.ok {
            let text = |k: &str, d: &str| r.json.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
            let mut s = self.s.borrow_mut();
            s.id_token = text("id_token", "");
            s.refresh_token = text("refresh_token", &s.refresh_token.clone());
            s.uid = text("user_id", &s.uid.clone());
            s.expires_at = self.clock.get() + text("expires_in", "3600").parse::<f64>().unwrap_or(0.0);
            drop(s);
            self.write_credentials();
            return Out::ok();
        }
        if r.network || r.status == 429 || r.status >= 500 {
            return Out { network: true, ..Out::fail("No connection.") };
        }
        let reason = message_for(&r.json, r.status, r.network);
        self.sign_out();
        self.events.borrow_mut().push(Event::AuthLost(reason.clone()));
        Out::fail(&reason)
    }

    /// Reloads the stored session (no token yet; the first call refreshes). Emits `SignedIn` when there is one.
    pub fn restore(&self) -> bool {
        let Some(Ok(Value::Object(stored))) = self.store.get(self.key).map(|t| serde_json::from_str::<Value>(&t)) else { return false };
        let text = |k: &str| stored.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let mut s = Session { uid: text("uid"), refresh_token: text("refresh_token"), email: text("email"), ..Session::default() };
        if s.uid.is_empty() || s.refresh_token.is_empty() {
            *self.s.borrow_mut() = Session { pending_email: text("pending_email"), ..Session::default() };
            return false;
        }
        s.pending_email = text("pending_email");
        let uid = s.uid.clone();
        *self.s.borrow_mut() = s;
        self.events.borrow_mut().push(Event::SignedIn(uid));
        true
    }

    pub fn sign_out(&self) {
        let was = self.is_signed_in();
        *self.s.borrow_mut() = Session::default();
        self.store.remove(self.key);
        if was {
            self.sign_outs.set(self.sign_outs.get() + 1);
            self.events.borrow_mut().push(Event::SignedOut);
        }
    }

    async fn identity_call(&self, method: &str, body: Value) -> Out {
        let r = self.rest.request_json("POST", &self.cfg.identity(method), json_headers(""), Some(body.to_string())).await;
        if !r.ok {
            return Out { network: r.network, ..Out::fail(&message_for(&r.json, r.status, r.network)) };
        }
        let now = self.clock.get();
        let uid = {
            let mut s = self.s.borrow_mut();
            let text = |k: &str, d: &str| r.json.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
            s.uid = text("localId", &s.uid.clone());
            s.id_token = text("idToken", &s.id_token.clone());
            s.refresh_token = text("refreshToken", &s.refresh_token.clone());
            s.email = text("email", "");
            s.expires_at = now + text("expiresIn", "3600").parse::<f64>().unwrap_or(0.0);
            s.signed_in_at = now;
            s.uid.clone()
        };
        self.write_credentials();
        self.events.borrow_mut().push(Event::SignedIn(uid));
        Out::ok()
    }

    fn write_credentials(&self) {
        let s = self.s.borrow();
        if !(!s.uid.is_empty() && !s.refresh_token.is_empty()) && s.pending_email.is_empty() {
            return;
        }
        let body = json!({"uid": s.uid, "refresh_token": s.refresh_token, "email": s.email, "pending_email": s.pending_email});
        if let Err(e) = self.store.set(self.key, &body.to_string()) {
            eprintln!("AuthService: the session will not survive a restart: {e}");
        }
    }
}

/// A player-facing sentence for a failed Identity Toolkit reply.
pub fn message_for(json: &Value, status: u16, network: bool) -> String {
    if network {
        return "No connection — check your network and try again.".into();
    }
    let code = json.get("error").and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("");
    let head = code.split(' ').next().unwrap_or("");
    match head {
        "USER_DISABLED" => "This account has been disabled.".into(),
        "TOO_MANY_ATTEMPTS_TRY_LATER" => "Too many attempts. Wait a few minutes and try again.".into(),
        "OPERATION_NOT_ALLOWED" => "That sign-in method is switched off for this game.".into(),
        "TOKEN_EXPIRED" | "USER_NOT_FOUND" | "INVALID_REFRESH_TOKEN" => "Your session expired. Please sign in again.".into(),
        "INVALID_EMAIL" => "That doesn't look like an email address.".into(),
        "INVALID_OOB_CODE" | "EXPIRED_OOB_CODE" => "That sign-in code has expired or was already used. Send a new link.".into(),
        "CREDENTIAL_TOO_OLD_LOGIN_AGAIN" => "Please sign in again, then try once more.".into(),
        "UNAUTHORIZED_DOMAIN" | "INVALID_CONTINUE_URI" => format!("Sign-in links aren't set up for this build yet ({head})."),
        _ if !code.is_empty() => format!("Sign-in failed ({code})."),
        _ => format!("Sign-in failed (status {status})."),
    }
}
