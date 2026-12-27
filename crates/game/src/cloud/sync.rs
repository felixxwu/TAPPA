//! Keeps the local profile and the player's one Firestore document in step: revision counters instead of clocks, a conflict prompt when both sides moved, debounce and backoff.

use super::auth::Auth;
use super::codec::{document, fields_of, int_field, string_field, update_mask, Config, Field};
use super::net::{json_headers, yield_now, Clock, Rest};
use super::{Event, Events, Out};
use crate::profile::Profile;
use crate::save::{iso_utc, Doc, Store, KEY_CARS, SCHEMA_VERSION};
use gdcompat::{fnv1a32, Rng};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

pub const PUSH_DEBOUNCE_SEC: f64 = 8.0;
pub const BACKOFF_START_SEC: f64 = 2.0;
pub const BACKOFF_MAX_SEC: f64 = 60.0;
const DOC_FIELDS: [&str; 5] = ["profile", "schema_version", "revision", "updated_utc", "device"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Idle,
    Working,
    Synced,
    Offline,
    Error,
    Conflict,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Remote {
    pub profile: String,
    pub schema_version: i64,
    pub revision: i64,
    pub updated_utc: String,
    pub device: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ConflictSummary {
    pub local: String,
    pub cloud: String,
    pub cloud_device: String,
    pub cloud_updated_utc: String,
}

const WAITING: &str = "A newer save loads in the main menu.";

struct Held {
    remote: Remote,
    chosen: bool,
}

pub struct State {
    pub status: Status,
    pub status_message: String,
    pub last_sync_utc: String,
    pub pending: bool,
    pub blocked_by_conflict: bool,
    pub enabled: bool,
    pub suspended: bool,
    pub debounce_due: Option<f64>,
    pub retry_due: Option<f64>,
    backoff: f64,
    remote_refused: bool,
    busy: bool,
    pulling: bool,
    pub conflict: Option<Remote>,
    pub may_land: bool,
    held: Option<Held>,
    rng: Rng,
}

pub struct Sync {
    pub st: RefCell<State>,
    pub profile: Rc<RefCell<Profile>>,
    pub auth: Rc<Auth>,
    rest: Rc<Rest>,
    store: Rc<dyn Store>,
    cfg: Rc<Config>,
    clock: Clock,
    events: Events,
}

pub fn to_document(profile_json: &str, schema_version: i64, revision: i64, updated_utc: &str, device: &str) -> Value {
    document(&[("profile", Field::Str(profile_json)), ("schema_version", Field::Int(schema_version)), ("revision", Field::Int(revision)), ("updated_utc", Field::Str(updated_utc)), ("device", Field::Str(device))])
}

pub fn from_document(doc: &Value) -> Option<Remote> {
    let f = fields_of(doc);
    f.contains_key("profile").then(|| Remote { profile: string_field(&f, "profile"), schema_version: int_field(&f, "schema_version"), revision: int_field(&f, "revision"), updated_utc: string_field(&f, "updated_utc"), device: string_field(&f, "device") })
}

fn owned_cars(p: &Doc) -> usize {
    let listed = |v: Option<&Value>| v.and_then(Value::as_array).map_or(0, Vec::len);
    listed(p.get(KEY_CARS)).max(listed(p.get("settings").and_then(|s| s.get("level_cars"))))
}

pub fn has_progress(p: &Doc) -> bool {
    let garage = p.get("settings").and_then(|s| s.get("garage")).and_then(Value::as_object).is_some_and(|g| !g.is_empty());
    owned_cars(p) > 1 || garage
}

pub fn describe_profile(p: &Doc) -> String {
    let cars = owned_cars(p);
    format!("{cars} {}", if cars == 1 { "car" } else { "cars" })
}

fn parse_profile(blob: &str) -> Option<Doc> {
    match serde_json::from_str(blob) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

impl Sync {
    pub fn new(profile: Rc<RefCell<Profile>>, auth: Rc<Auth>, rest: Rc<Rest>, store: Rc<dyn Store>, cfg: Rc<Config>, clock: Clock, events: Events) -> Sync {
        let st = State { status: Status::Idle, status_message: String::new(), last_sync_utc: String::new(), pending: false, blocked_by_conflict: false, enabled: true, suspended: false, debounce_due: None, retry_due: None, backoff: BACKOFF_START_SEC, remote_refused: false, busy: false, pulling: false, conflict: None, may_land: true, held: None, rng: gdcompat::streams::make_stream(0, "cloud_sync", 0) };
        Sync { st: RefCell::new(st), profile, auth, rest, store, cfg, clock, events }
    }

    pub fn can_sync(&self) -> bool {
        let st = self.st.borrow();
        st.enabled && !st.suspended && self.auth.is_signed_in()
    }

    fn still_syncing(&self, uid: &str) -> bool {
        self.can_sync() && self.auth.uid() == uid
    }

    pub fn request_push(&self) {
        if !self.can_sync() {
            return;
        }
        let now = self.clock.get();
        let mut st = self.st.borrow_mut();
        st.pending = true;
        st.debounce_due.get_or_insert(now + PUSH_DEBOUNCE_SEC);
    }

    pub fn due(&self) -> bool {
        let now = self.clock.get();
        let mut st = self.st.borrow_mut();
        let retry = st.retry_due.is_some_and(|d| now >= d);
        let fired = retry || st.debounce_due.is_some_and(|d| now >= d);
        let wanted = retry || (fired && st.pending);
        if fired {
            st.debounce_due = None;
            st.retry_due = None;
        }
        drop(st);
        wanted && self.may_start()
    }

    pub fn flush(&self) -> bool {
        if !self.can_sync() || !self.st.borrow().pending {
            return false;
        }
        self.st.borrow_mut().debounce_due = None;
        self.may_start()
    }

    fn may_start(&self) -> bool {
        let now = self.clock.get();
        let (blocked, refused, busy) = {
            let st = self.st.borrow();
            (st.blocked_by_conflict || st.held.is_some(), st.remote_refused, st.busy || st.pulling)
        };
        if blocked || refused || !self.can_sync() {
            return false;
        }
        if busy {
            self.st.borrow_mut().debounce_due = Some(now + PUSH_DEBOUNCE_SEC);
            return false;
        }
        true
    }

    pub fn reset_for_account(&self) {
        {
            let mut st = self.st.borrow_mut();
            st.debounce_due = None;
            st.retry_due = None;
            st.conflict = None;
            st.held = None;
            st.blocked_by_conflict = false;
            st.remote_refused = false;
            st.pending = false;
            st.enabled = true;
            st.backoff = BACKOFF_START_SEC;
        }
        self.set_status(Status::Idle, "");
    }

    pub async fn stop(&self) {
        {
            let mut st = self.st.borrow_mut();
            st.enabled = false;
            st.debounce_due = None;
            st.retry_due = None;
        }
        self.wait_for_round_trips().await;
    }

    pub fn restart(&self) {
        let now = self.clock.get();
        let mut st = self.st.borrow_mut();
        st.enabled = true;
        st.retry_due.get_or_insert(now);
    }

    pub async fn delete_document(&self) -> Out {
        if !self.auth.is_signed_in() {
            return Out::fail("Not signed in.");
        }
        let fresh = self.auth.ensure_fresh_token().await;
        if !fresh.ok {
            return self.fail_from_auth(fresh);
        }
        let r = self.rest.request_json("DELETE", &self.cfg.user_doc(&self.auth.uid()), json_headers(&self.auth.id_token()), None).await;
        if !r.ok && r.status != 404 {
            return self.fail_from_response(r.status, r.network, &r.error);
        }
        Out::ok()
    }

    async fn wait_for_round_trips(&self) {
        while {
            let st = self.st.borrow();
            st.busy || st.pulling
        } {
            yield_now().await;
        }
    }

    pub async fn pull(&self) -> Out {
        self.wait_for_round_trips().await;
        self.st.borrow_mut().pulling = true;
        let out = self.pull_inner().await;
        self.st.borrow_mut().pulling = false;
        out
    }

    async fn pull_inner(&self) -> Out {
        if !self.can_sync() {
            return Out::state(false, "offline", "Not signed in.");
        }
        self.set_status(Status::Working, "Checking…");
        let replacements = self.profile.borrow().replacements;
        let fresh = self.auth.ensure_fresh_token().await;
        if !fresh.ok {
            return self.fail_from_auth(fresh);
        }
        let uid = self.auth.uid();
        let r = self.rest.request_json("GET", &self.cfg.user_doc(&uid), json_headers(&self.auth.id_token()), None).await;
        if !self.still_syncing(&uid) {
            return Out::state(false, "offline", "Not syncing now.");
        }
        let wiped_meanwhile = self.profile.borrow().replacements != replacements;
        if wiped_meanwhile {
            return Out::state(false, "superseded", "Your progress was reset.");
        }
        if !r.ok && r.status != 404 {
            return self.fail_from_response(r.status, r.network, &r.error);
        }
        let held = {
            let mut st = self.st.borrow_mut();
            st.conflict = None;
            st.blocked_by_conflict = false;
            st.held.take()
        };
        if r.status == 404 {
            self.st.borrow_mut().remote_refused = false;
            let pushed = self.push(true).await;
            return Out { state: "no_cloud".into(), ..pushed };
        }
        let Some(remote) = from_document(&r.json) else {
            return self.refuse("unreadable", "Cloud save is unreadable.");
        };
        if remote.schema_version > SCHEMA_VERSION {
            return self.refuse("newer_schema", "Cloud save needs a newer version of the game.");
        }
        self.st.borrow_mut().remote_refused = false;
        if remote.schema_version < SCHEMA_VERSION {
            self.adopt_bookkeeping(&uid, remote.revision);
            self.st.borrow_mut().pending = true;
            let replaced = self.push(true).await;
            return Out { state: "obsolete".into(), ..replaced };
        }
        if self.is_own_unanswered_upload(&remote) {
            self.adopt_bookkeeping(&uid, remote.revision);
        }
        let agreed = self.agreed_revision();
        let local_moved = self.profile.borrow().has_unsynced();
        let pending = self.st.borrow().pending;
        let chosen = held.is_some_and(|h| h.chosen && h.remote.revision == remote.revision);
        let would_blank_the_cloud = (local_moved || pending) && self.local_is_wiped() && remote_has_progress(&remote);
        if remote.revision <= agreed && !chosen && !would_blank_the_cloud {
            if local_moved || pending {
                let pushed = self.push(true).await;
                return Out { state: "pushed".into(), ..pushed };
            }
            self.set_status(Status::Synced, "Up to date");
            return Out::state(true, "up_to_date", "");
        }
        let wipe = !local_moved && !self.local_is_wiped() && parse_profile(&remote.profile).is_some_and(|p| !has_progress(&p));
        if wipe || self.st.borrow().may_land {
            return self.land(remote, chosen);
        }
        self.hold(remote, chosen)
    }

    fn hold(&self, remote: Remote, chosen: bool) -> Out {
        self.st.borrow_mut().held = Some(Held { remote, chosen });
        self.set_status(Status::Synced, WAITING);
        Out::state(true, "held", "")
    }

    pub fn land_held(&self) {
        let ready = {
            let st = self.st.borrow();
            st.may_land && !st.busy && !st.pulling
        };
        if !ready || !self.can_sync() {
            return;
        }
        let held = self.st.borrow_mut().held.take();
        if let Some(Held { remote, chosen }) = held {
            self.land(remote, chosen);
        }
    }

    fn land(&self, remote: Remote, chosen: bool) -> Out {
        let newer = remote.revision > self.agreed_revision();
        if chosen || (newer && !self.profile.borrow().has_unsynced()) {
            return self.applied_or_refused(&remote, chosen);
        }
        if newer && self.local_is_wiped() && remote_has_progress(&remote) {
            let recovered = self.apply_remote(&remote, true);
            if recovered.ok {
                self.set_status(Status::Synced, "Up to date");
                return Out::state(true, "applied", "");
            }
        }
        self.raise_conflict(remote)
    }

    fn applied_or_refused(&self, remote: &Remote, backup: bool) -> Out {
        let applied = self.apply_remote(remote, backup);
        if !applied.ok {
            self.st.borrow_mut().remote_refused = true;
            self.set_status(Status::Error, &applied.error);
            return Out::state(false, "apply_failed", &applied.error);
        }
        self.set_status(Status::Synced, "Up to date");
        Out::state(true, "applied", "")
    }

    fn refuse(&self, state: &str, message: &str) -> Out {
        self.st.borrow_mut().remote_refused = true;
        self.set_status(Status::Error, message);
        Out::state(false, state, message)
    }

    fn adopt_bookkeeping(&self, uid: &str, revision: i64) {
        let mut p = self.profile.borrow_mut();
        p.doc.insert("cloud_revision".into(), json!(revision));
        p.doc.insert("cloud_uid".into(), json!(uid));
    }

    fn remember_upload(&self, blob: &str) {
        let mut p = self.profile.borrow_mut();
        p.doc.insert("cloud_upload_hash".into(), json!(fnv1a32(blob)));
        p.save_now(&*self.store);
    }

    fn is_own_unanswered_upload(&self, remote: &Remote) -> bool {
        self.profile.borrow().doc.get("cloud_upload_hash").and_then(Value::as_u64) == Some(fnv1a32(&remote.profile) as u64)
    }

    fn raise_conflict(&self, remote: Remote) -> Out {
        {
            let mut st = self.st.borrow_mut();
            st.conflict = Some(remote);
            st.blocked_by_conflict = true;
        }
        self.set_status(Status::Conflict, "Your progress differs from the cloud.");
        self.events.borrow_mut().push(Event::ConflictDetected(self.conflict_summary().unwrap()));
        Out::state(true, "conflict", "")
    }

    pub async fn push(&self, force: bool) -> Out {
        if !self.can_sync() {
            return Out::fail("Not signed in.");
        }
        {
            let st = self.st.borrow();
            if st.blocked_by_conflict && !force {
                return Out::fail("Resolve the sync conflict first.");
            }
            if st.held.is_some() && !force {
                return Out::fail(WAITING);
            }
            if st.remote_refused && !force {
                return Out::fail("The cloud save can't be replaced by this version.");
            }
            if st.busy || (!st.pending && !force) {
                return Out::ok();
            }
        }
        self.st.borrow_mut().busy = true;
        let out = self.push_inner().await;
        self.st.borrow_mut().busy = false;
        out
    }

    async fn push_inner(&self) -> Out {
        self.set_status(Status::Working, "Saving to cloud…");
        let uid = self.auth.uid();
        let fresh = self.auth.ensure_fresh_token().await;
        if !fresh.ok {
            return self.fail_from_auth(fresh);
        }
        if !self.still_syncing(&uid) {
            return Out::fail("Not syncing now.");
        }
        let revision = self.agreed_revision() + 1;
        let stamp = iso_utc(self.clock.get());
        let (mut blob, progress, changes_uploaded) = { let p = self.profile.borrow(); (p.doc.clone(), p.progress_settings(), p.changes) };
        blob.insert("unsynced".into(), json!(false));
        blob.insert("cloud_revision".into(), json!(revision));
        blob.insert("cloud_uid".into(), json!(uid));
        blob.insert("cloud_upload_hash".into(), Value::Null);
        blob.insert("settings".into(), Value::Object(progress));
        let blob = Value::Object(blob).to_string();
        let payload = to_document(&blob, SCHEMA_VERSION, revision, &stamp, &self.cfg.device_tag());
        let url = format!("{}{}", self.cfg.user_doc(&uid), update_mask(&DOC_FIELDS));
        self.remember_upload(&blob);
        let r = self.rest.request_json("PATCH", &url, json_headers(&self.auth.id_token()), Some(payload.to_string())).await;
        if !r.ok {
            return self.fail_from_response(r.status, r.network, &r.error);
        }
        self.adopt_bookkeeping(&uid, revision);
        let caught_up = self.profile.borrow().changes == changes_uploaded;
        if caught_up {
            self.profile.borrow_mut().mark_synced(&*self.store);
            self.st.borrow_mut().pending = false;
        } else {
            self.st.borrow_mut().debounce_due = Some(self.clock.get() + PUSH_DEBOUNCE_SEC);
        }
        self.st.borrow_mut().last_sync_utc = stamp;
        self.set_status(Status::Synced, "Up to date");
        Out::ok()
    }

    pub async fn push_wipe(&self) -> Out {
        self.wait_for_round_trips().await;
        self.st.borrow_mut().pulling = true;
        let out = self.push_wipe_inner().await;
        self.st.borrow_mut().pulling = false;
        out
    }

    async fn push_wipe_inner(&self) -> Out {
        if !self.can_sync() {
            return Out::fail("Not signed in.");
        }
        {
            let mut st = self.st.borrow_mut();
            st.conflict = None;
            st.held = None;
            st.blocked_by_conflict = false;
            st.pending = true;
        }
        self.set_status(Status::Working, "Saving to cloud…");
        let uid = self.auth.uid();
        let fresh = self.auth.ensure_fresh_token().await;
        if !fresh.ok {
            return self.fail_from_auth(fresh);
        }
        let r = self.rest.request_json("GET", &self.cfg.user_doc(&uid), json_headers(&self.auth.id_token()), None).await;
        if !self.still_syncing(&uid) {
            return Out::fail("Not syncing now.");
        }
        if !r.ok && r.status != 404 {
            return self.fail_from_response(r.status, r.network, &r.error);
        }
        let cloud_revision = int_field(&fields_of(&r.json), "revision");
        if cloud_revision > self.agreed_revision() {
            self.adopt_bookkeeping(&uid, cloud_revision);
        }
        self.push(true).await
    }

    fn local_is_wiped(&self) -> bool {
        !has_progress(&self.profile.borrow().doc)
    }

    pub fn conflict_summary(&self) -> Option<ConflictSummary> {
        let st = self.st.borrow();
        let c = st.conflict.as_ref()?;
        Some(ConflictSummary {
            local: describe_profile(&self.profile.borrow().doc),
            cloud: describe_profile(&parse_profile(&c.profile).unwrap_or_default()),
            cloud_device: if c.device.is_empty() { "another device".into() } else { c.device.clone() },
            cloud_updated_utc: c.updated_utc.clone(),
        })
    }

    pub async fn resolve_keep_local(&self) -> Out {
        let Some(conflict) = self.st.borrow().conflict.clone() else { return Out::fail("No conflict to resolve.") };
        let uid = self.auth.uid();
        let fresh = self.auth.ensure_fresh_token().await;
        if !fresh.ok {
            return self.unresolved(self.fail_from_auth(fresh));
        }
        let r = self.rest.request_json("GET", &self.cfg.user_doc(&uid), json_headers(&self.auth.id_token()), None).await;
        if !self.still_syncing(&uid) {
            return Out::fail("Not syncing now.");
        }
        if !r.ok && r.status != 404 {
            return self.unresolved(self.fail_from_response(r.status, r.network, &r.error));
        }
        if r.ok {
            let latest = from_document(&r.json);
            if latest.as_ref().is_none_or(|l| l.schema_version > SCHEMA_VERSION) {
                let refusal = if latest.is_none() { "Cloud save is unreadable." } else { "Cloud save needs a newer version of the game." };
                self.st.borrow_mut().remote_refused = true;
                self.set_status(Status::Error, refusal);
                return Out::fail(refusal);
            }
            let latest = latest.unwrap();
            if latest.revision != conflict.revision {
                self.st.borrow_mut().conflict = Some(latest);
                self.events.borrow_mut().push(Event::ConflictDetected(self.conflict_summary().unwrap()));
                return Out::fail("The cloud save changed again. Choose again.");
            }
        }
        if let Some(overwritten) = parse_profile(&conflict.profile) {
            self.profile.borrow().write_conflict_backup(&*self.store, Some(&overwritten));
        }
        self.adopt_bookkeeping(&uid, conflict.revision);
        {
            let mut st = self.st.borrow_mut();
            st.conflict = None;
            st.blocked_by_conflict = false;
            st.pending = true;
        }
        self.push(true).await
    }

    pub fn resolve_use_cloud(&self) -> Out {
        let Some(remote) = self.st.borrow_mut().conflict.take() else { return Out::fail("No conflict to resolve.") };
        self.st.borrow_mut().blocked_by_conflict = false;
        if !self.st.borrow().may_land {
            return self.hold(remote, true);
        }
        let applied = self.apply_remote(&remote, true);
        if !applied.ok {
            self.set_status(Status::Error, &applied.error);
            return applied;
        }
        self.set_status(Status::Synced, "Up to date");
        Out::ok()
    }

    pub fn resolve_later(&self) {
        if self.st.borrow().conflict.is_none() {
            return;
        }
        self.st.borrow_mut().blocked_by_conflict = true;
        self.set_status(Status::Conflict, "Sync paused — your progress differs from the cloud.");
    }

    pub fn apply_remote(&self, remote: &Remote, backup: bool) -> Out {
        let Some(parsed) = parse_profile(&remote.profile) else { return Out::fail("Cloud save is unreadable.") };
        let uid = self.auth.uid();
        {
            let mut p = self.profile.borrow_mut();
            if backup {
                p.write_conflict_backup(&*self.store, None);
            }
            if !p.adopt_profile(&parsed) {
                return Out::fail("Cloud save is from a different version of the game.");
            }
            p.doc.insert("cloud_revision".into(), json!(remote.revision));
            p.doc.insert("cloud_uid".into(), json!(uid));
        }
        {
            let mut st = self.st.borrow_mut();
            st.pending = false;
            st.last_sync_utc = remote.updated_utc.clone();
        }
        self.profile.borrow_mut().mark_synced(&*self.store);
        self.events.borrow_mut().push(Event::ProfileReplaced);
        Out::ok()
    }

    fn agreed_revision(&self) -> i64 {
        let p = self.profile.borrow();
        if p.doc.get("cloud_uid").and_then(Value::as_str).unwrap_or("") != self.auth.uid() {
            return 0;
        }
        p.doc.get("cloud_revision").and_then(Value::as_f64).unwrap_or(0.0) as i64
    }

    fn fail_from_auth(&self, r: Out) -> Out {
        if r.network {
            self.go_offline(&r.error);
            return Out::state(false, "offline", &r.error);
        }
        self.set_status(Status::Error, &r.error);
        Out::state(false, "auth", &r.error)
    }

    fn fail_from_response(&self, status: u16, network: bool, error: &str) -> Out {
        if network || status == 429 || status >= 500 {
            self.go_offline("No connection — will retry.");
            return Out::state(false, "offline", "No connection — will retry.");
        }
        if status == 401 || status == 403 {
            let m = format!("Cloud sync was refused ({status}). Check the Firestore rules.");
            self.set_status(Status::Error, &m);
            return Out::state(false, "denied", &m);
        }
        let m = format!("Cloud sync failed ({}).", if error.is_empty() { "unknown" } else { error });
        self.set_status(Status::Error, &m);
        Out::state(false, "error", &m)
    }

    fn unresolved(&self, mut failure: Out) -> Out {
        if failure.state == "offline" {
            self.st.borrow_mut().blocked_by_conflict = false;
            failure.error = "No connection. Nothing changed; you'll be asked again.".into();
        }
        failure
    }

    fn go_offline(&self, message: &str) {
        self.set_status(Status::Offline, message);
        let now = self.clock.get();
        let mut st = self.st.borrow_mut();
        let jitter = st.rng.randf_range(0.8, 1.2) as f64;
        st.retry_due = Some(now + st.backoff * jitter);
        st.backoff = (st.backoff * 2.0).min(BACKOFF_MAX_SEC);
    }

    fn set_status(&self, status: Status, message: &str) {
        let mut st = self.st.borrow_mut();
        st.status = status;
        st.status_message = message.to_string();
        if status == Status::Synced {
            st.retry_due = None;
            st.backoff = BACKOFF_START_SEC;
        }
        drop(st);
        self.events.borrow_mut().push(Event::StateChanged);
    }
}

fn remote_has_progress(remote: &Remote) -> bool {
    parse_profile(&remote.profile).is_some_and(|p| has_progress(&p))
}
