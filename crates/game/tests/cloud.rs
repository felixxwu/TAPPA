//! The cloud save scenarios from tests/headless (sync, conflicts, auth, deletion) against an in-memory fake Firebase; no network.

use game::cloud::net::{Poller, Raw, Req, Transport};
use game::cloud::sync::Status;
use game::cloud::{codec::Config, Cloud, Event, Out};
use game::profile::Profile;
use game::save::{MemStore, Store};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
struct Server {
    docs: HashMap<String, Value>,
    users: Vec<String>,
    offline: bool,
    refuse_refresh: bool,
    hold_replies: bool,
    hold_upload_replies: bool,
    lose_upload_replies: bool,
    log: Vec<(String, String, Option<Value>)>,
}

struct Fake(Rc<RefCell<Server>>);

fn reply(status: u16, body: Value) -> Result<Raw, String> {
    Ok(Raw { status, body: body.to_string().into_bytes() })
}

impl Transport for Fake {
    fn start(&self, req: Req) -> Poller {
        let mut s = self.0.borrow_mut();
        let body: Option<Value> = req.body.as_ref().and_then(|b| serde_json::from_slice(b).ok());
        s.log.push((req.method.clone(), req.url.clone(), body.clone()));
        let out = if s.offline { Err("down".to_string()) } else { s.route(&req, body) };
        let mut out = Some(out);
        let server = self.0.clone();
        let upload = req.method == "PATCH";
        Box::new(move || if server.borrow().hold_replies || (upload && server.borrow().hold_upload_replies) { None } else { out.take() })
    }
}

impl Server {
    fn route(&mut self, req: &Req, body: Option<Value>) -> Result<Raw, String> {
        let url = req.url.as_str();
        if url.contains("accounts:sendOobCode") {
            return reply(200, json!({}));
        }
        if url.contains("accounts:signInWithEmailLink") {
            let b = body.unwrap();
            if b["oobCode"] == "bad" {
                return reply(400, json!({"error": {"message": "INVALID_OOB_CODE"}}));
            }
            let email = b["email"].as_str().unwrap().to_string();
            let uid = if b["oobCode"] == "other" { "uid-other".to_string() } else { format!("uid-{email}") };
            if !self.users.contains(&uid) {
                self.users.push(uid.clone());
            }
            return reply(200, json!({"localId": uid, "idToken": "id", "refreshToken": format!("r-{uid}"), "email": email, "expiresIn": "3600"}));
        }
        if url.contains("accounts:signUp") {
            let uid = format!("anon-{}", self.users.len());
            self.users.push(uid.clone());
            return reply(200, json!({"localId": uid, "idToken": "anon-id", "refreshToken": format!("r-{uid}"), "expiresIn": "3600"}));
        }
        if url.contains("accounts:delete") {
            self.users.clear();
            return reply(200, json!({}));
        }
        if url.contains("securetoken") {
            if self.refuse_refresh {
                return reply(400, json!({"error": {"message": "TOKEN_EXPIRED"}}));
            }
            let form = String::from_utf8(req.body.clone().unwrap()).unwrap();
            let token = game::cloud::net::uri_decode(form.split("refresh_token=").nth(1).unwrap());
            return reply(200, json!({"id_token": "id2", "refresh_token": token, "user_id": token.trim_start_matches("r-"), "expires_in": "3600"}));
        }
        let uid = url.split("/users/").nth(1).unwrap().split('?').next().unwrap().to_string();
        match req.method.as_str() {
            "GET" => match self.docs.get(&uid) {
                Some(d) => reply(200, d.clone()),
                None => reply(404, json!({})),
            },
            "PATCH" => {
                self.docs.insert(uid, body.unwrap());
                if self.lose_upload_replies { Err("connection lost".to_string()) } else { reply(200, json!({})) }
            }
            _ => {
                self.docs.remove(&uid);
                reply(200, json!({}))
            }
        }
    }
}

struct Device {
    cloud: Cloud,
    profile: Profile,
    store: Rc<MemStore>,
    now: f64,
}

impl Device {
    fn new(server: &Rc<RefCell<Server>>, config: Config) -> Device {
        let store = Rc::new(MemStore::default());
        let mut profile = Profile::default();
        profile.load_or_new(&*store);
        let cloud = Cloud::new(Rc::new(Fake(server.clone())), store.clone(), config);
        Device { cloud, profile, store, now: 1000.0 }
    }

    fn relaunch(&mut self, server: &Rc<RefCell<Server>>) {
        self.profile.save_now(&*self.store);
        self.launch_after_being_killed(server);
    }

    fn launch_after_being_killed(&mut self, server: &Rc<RefCell<Server>>) {
        self.profile = Profile::default();
        self.profile.load_or_new(&*self.store);
        self.cloud = Cloud::new(Rc::new(Fake(server.clone())), self.store.clone(), Config::new(false, "linux", false));
        self.cloud.boot(None);
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 10.0) as usize {
            self.now += 0.1;
            self.cloud.tick(&mut self.profile, self.now);
        }
    }

    fn finish(&mut self, op: game::cloud::net::Op<Out>) -> Out {
        for _ in 0..600 {
            self.run(0.1);
            if let Some(o) = op.take() {
                return o;
            }
        }
        panic!("operation never finished");
    }

    fn sign_in(&mut self, email: &str) {
        let sent = self.cloud.send_sign_in_link(email);
        assert!(self.finish(sent).ok);
        let op = self.cloud.sign_in_with_link("code", email);
        assert!(self.finish(op).ok);
        self.run(2.0);
    }

    fn earn(&mut self, cars: usize) {
        for _ in 0..cars {
            self.profile.grant_car("fixture", self.now);
        }
    }

    fn revision(&self) -> i64 {
        self.profile.doc["cloud_revision"].as_i64().unwrap_or(0)
    }
}

fn setup() -> (Rc<RefCell<Server>>, Device) {
    let server = Rc::new(RefCell::new(Server::default()));
    let d = Device::new(&server, Config::new(false, "linux", false));
    (server, d)
}

fn remote_profile(server: &Rc<RefCell<Server>>, uid: &str) -> Value {
    let f = server.borrow().docs[uid]["fields"]["profile"]["stringValue"].as_str().unwrap().to_string();
    serde_json::from_str(&f).unwrap()
}

#[test]
fn first_sign_in_uploads_progress_settings_but_not_device_settings() {
    let (server, mut d) = setup();
    d.profile.set_setting("volume", json!(0.5), d.now);
    d.profile.set_setting("run_stats", json!(40), d.now);
    d.sign_in("a@b.co");
    assert_eq!(d.cloud.sync_status(), Status::Synced);
    let blob = remote_profile(&server, "uid-a@b.co");
    assert!(blob["settings"].get("volume").is_none());
    assert_eq!(blob["settings"]["run_stats"], 40);
    assert_eq!(d.revision(), 1);
    assert_eq!(d.profile.get_setting("volume"), Some(&json!(0.5)));
}

#[test]
fn progress_uploads_after_the_debounce_with_a_higher_revision() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.earn(2);
    d.run(2.0);
    assert_eq!(d.revision(), 1);
    d.run(10.0);
    assert_eq!(d.revision(), 2);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 2);
    assert!(!d.profile.has_unsynced());
}

#[test]
fn another_device_adopts_the_cloud_copy() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    a.earn(2);
    a.run(12.0);
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.profile.set_setting("volume", json!(0.2), b.now);
    b.sign_in("a@b.co");
    assert_eq!(b.profile.doc["cars"].as_array().unwrap().len(), 2);
    assert_eq!(b.profile.get_setting("volume"), Some(&json!(0.2)));
    assert!(b.cloud.take_events().contains(&Event::ProfileReplaced));
}

#[test]
fn progress_kept_in_settings_reaches_another_device() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    a.profile.set_setting("level_money", json!(900), a.now);
    a.profile.set_setting("run_stats", json!(55), a.now);
    assert!(a.profile.has_unsynced());
    a.run(12.0);
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    assert_eq!(b.profile.get_setting("level_money"), Some(&json!(900)));
    assert_eq!(b.profile.get_setting("run_stats"), Some(&json!(55)));
}

#[test]
fn both_sides_moving_raises_a_conflict_that_either_choice_resolves() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    a.earn(2);
    a.run(12.0);
    b.earn(3);
    b.run(12.0);
    assert_eq!(b.cloud.sync_status(), Status::Conflict);
    assert!(b.cloud.take_events().iter().any(|e| matches!(e, Event::ConflictDetected(_))));

    let keep = b.cloud.resolve_keep_local();
    assert!(b.finish(keep).ok);
    assert!(b.store.get("profile.json.conflict.bak").is_some());
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 3);

    a.earn(1);
    a.run(12.0);
    assert_eq!(a.cloud.sync_status(), Status::Conflict);
    let take = a.cloud.resolve_use_cloud();
    assert!(a.finish(take).ok);
    assert_eq!(a.profile.doc["cars"].as_array().unwrap().len(), 3);
    assert_eq!(a.cloud.sync_status(), Status::Synced);
}

fn wipe(d: &mut Device) -> game::cloud::net::Op<Out> {
    d.profile.reset_new_game(&*d.store);
    d.cloud.publish_local_wipe()
}

fn cars(d: &Device) -> usize {
    d.profile.doc["cars"].as_array().unwrap().len()
}

#[test]
fn a_wipe_during_a_conflict_reaches_a_device_that_was_further_ahead() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    for _ in 0..3 {
        a.earn(1);
        a.run(12.0);
    }
    b.earn(2);
    b.run(12.0);
    assert_eq!(b.cloud.sync_status(), Status::Conflict);

    let op = wipe(&mut b);
    assert!(b.finish(op).ok);
    assert!(b.revision() > a.revision());
    a.cloud.resume();
    a.run(2.0);
    assert_eq!(cars(&a), 0, "the wiped save replaces the old career");
    b.cloud.resume();
    b.run(2.0);
    assert_eq!(cars(&b), 0);
    assert!(!b.cloud.has_conflict());
}

#[test]
fn a_check_under_way_during_a_wipe_does_not_bring_the_old_career_back() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    a.earn(3);
    a.run(12.0);

    server.borrow_mut().hold_replies = true;
    b.cloud.resume();
    b.run(0.5);
    let op = wipe(&mut b);
    b.run(0.5);
    server.borrow_mut().hold_replies = false;
    assert!(b.finish(op).ok);
    assert_eq!(cars(&b), 0);
    assert!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().is_empty());
}

#[test]
fn keeping_this_device_without_a_connection_asks_again_once_it_returns() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    a.earn(2);
    a.run(12.0);
    b.earn(3);
    b.run(12.0);
    b.cloud.take_events();

    server.borrow_mut().offline = true;
    let keep = b.cloud.resolve_keep_local();
    assert!(!b.finish(keep).ok);
    b.run(30.0);
    assert!(b.cloud.conflict().is_some(), "the choice is still open");
    server.borrow_mut().offline = false;
    b.run(90.0);
    assert!(b.cloud.take_events().iter().any(|e| matches!(e, Event::ConflictDetected(_))));
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 2, "nothing is uploaded before the player chooses");
}

#[test]
fn going_offline_retries_with_backoff_until_it_lands() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    server.borrow_mut().offline = true;
    d.earn(2);
    d.run(12.0);
    assert_eq!(d.cloud.sync_status(), Status::Offline);
    server.borrow_mut().offline = false;
    d.run(90.0);
    assert_eq!(d.cloud.sync_status(), Status::Synced);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 2);
}

#[test]
fn an_upload_whose_reply_was_lost_is_not_a_conflict_with_itself() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    server.borrow_mut().lose_upload_replies = true;
    d.earn(2);
    d.run(9.0);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 2, "the upload itself landed");
    d.earn(1);
    server.borrow_mut().lose_upload_replies = false;
    d.run(90.0);
    assert!(!d.cloud.has_conflict());
    assert_eq!(d.cloud.sync_status(), Status::Synced);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 3);
}

#[test]
fn closing_the_game_before_an_upload_is_answered_is_not_a_conflict_at_the_next_launch() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.earn(2);
    d.profile.flush_and_sync(&*d.store);
    server.borrow_mut().lose_upload_replies = true;
    d.run(0.5);
    server.borrow_mut().lose_upload_replies = false;
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 2, "the upload itself landed");
    d.launch_after_being_killed(&server);
    d.run(5.0);
    assert!(!d.cloud.has_conflict());
    assert_eq!(d.cloud.sync_status(), Status::Synced);
    assert_eq!(cars(&d), 2);
}

#[test]
fn another_device_playing_on_after_a_lost_reply_is_still_a_conflict() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    server.borrow_mut().lose_upload_replies = true;
    a.earn(2);
    a.run(9.0);
    server.borrow_mut().lose_upload_replies = false;
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    b.earn(1);
    b.now += 60.0;
    b.run(12.0);
    a.earn(2);
    a.run(90.0);
    assert!(a.cloud.has_conflict());
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 3);
}

fn cloud_stamp(server: &Rc<RefCell<Server>>, uid: &str) -> String {
    server.borrow().docs[uid]["fields"]["updated_utc"]["stringValue"].as_str().unwrap().to_string()
}

#[test]
fn another_device_uploading_in_the_same_second_by_its_own_clock_is_still_a_conflict() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    a.earn(2);
    a.now = 2000.0;
    a.run(9.0);
    let sent = cloud_stamp(&server, "uid-a@b.co");
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    b.earn(3);
    b.now = 1999.95;
    b.run(9.0);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 5);
    assert_eq!(cloud_stamp(&server, "uid-a@b.co"), sent, "both clocks showed the same second");
    a.earn(1);
    a.run(9.0);
    assert!(a.cloud.has_conflict());
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 5);
}

#[test]
fn progress_made_after_signing_out_of_an_unanswered_upload_is_uploaded_at_the_next_sign_in() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.earn(2);
    d.profile.flush_and_sync(&*d.store);
    server.borrow_mut().hold_upload_replies = true;
    d.run(0.5);
    assert_eq!(server.borrow().log.last().unwrap().0, "PATCH");
    d.cloud.sign_out();
    d.earn(1);
    d.run(0.5);
    server.borrow_mut().hold_upload_replies = false;
    d.run(0.5);
    assert!(d.profile.has_unsynced());
    d.sign_in("a@b.co");
    assert!(!d.cloud.has_conflict());
    assert_eq!(cars(&d), 3);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 3);
}

#[test]
fn a_check_queued_behind_a_sign_in_does_not_give_one_account_the_others_save() {
    let (server, mut other) = setup();
    other.sign_in("b@b.co");
    other.earn(5);
    other.run(12.0);
    let mut d = Device::new(&server, Config::new(false, "linux", false));
    d.sign_in("a@b.co");
    for _ in 0..3 {
        d.earn(1);
        d.run(12.0);
    }
    let sent = d.cloud.send_sign_in_link("b@b.co");
    assert!(d.finish(sent).ok);
    let mut elsewhere = Device::new(&server, Config::new(false, "linux", false));
    elsewhere.sign_in("a@b.co");
    elsewhere.earn(1);
    elsewhere.run(12.0);
    server.borrow_mut().hold_replies = true;
    d.cloud.open_link("https://tappa.felixwu.me/sign-in?oobCode=abc123");
    d.cloud.resume();
    d.run(0.5);
    server.borrow_mut().hold_replies = false;
    d.run(5.0);
    assert_eq!(cars(&d), 5, "the save of the account now signed in");
    d.earn(1);
    d.run(12.0);
    assert_eq!(remote_profile(&server, "uid-b@b.co")["cars"].as_array().unwrap().len(), 6);
}

#[test]
fn a_launch_without_a_connection_catches_up_once_it_returns() {
    let (server, mut a) = setup();
    a.sign_in("a@b.co");
    let mut b = Device::new(&server, Config::new(false, "linux", false));
    b.sign_in("a@b.co");
    a.earn(2);
    a.run(12.0);

    server.borrow_mut().offline = true;
    b.relaunch(&server);
    b.run(30.0);
    assert_eq!(b.cloud.sync_status(), Status::Offline);
    server.borrow_mut().offline = false;
    b.run(90.0);
    assert_eq!(b.cloud.sync_status(), Status::Synced);
    assert_eq!(b.profile.doc["cars"].as_array().unwrap().len(), 2, "the newer cloud copy arrives without the player changing anything");
    let settled = server.borrow().log.len();
    b.run(90.0);
    assert_eq!(server.borrow().log.len(), settled, "the retries stop once it is in step");
}

#[test]
fn offline_progress_uploads_after_a_relaunch_that_was_also_offline() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    server.borrow_mut().offline = true;
    d.earn(2);
    d.run(12.0);
    d.relaunch(&server);
    d.run(30.0);
    server.borrow_mut().offline = false;
    d.run(90.0);
    assert_eq!(remote_profile(&server, "uid-a@b.co")["cars"].as_array().unwrap().len(), 2);
    assert!(!d.profile.has_unsynced());
}

#[test]
fn a_refused_refresh_signs_out_and_says_why() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.cloud.take_events();
    server.borrow_mut().refuse_refresh = true;
    d.run(4000.0);
    d.earn(2);
    d.run(12.0);
    assert!(!d.cloud.is_signed_in());
    assert!(d.cloud.take_events().iter().any(|e| matches!(e, Event::AuthLost(_))));
}

#[test]
fn signing_out_during_a_token_refresh_stays_signed_out() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.run(4000.0);
    server.borrow_mut().hold_replies = true;
    d.cloud.resume();
    d.run(0.5);
    assert!(server.borrow().log.last().unwrap().1.contains("securetoken"));
    d.cloud.sign_out();
    server.borrow_mut().hold_replies = false;
    d.run(1.0);
    assert!(!d.cloud.is_signed_in());
    assert!(d.store.get("auth.json").is_none());
}

#[test]
fn a_wrong_code_fails_with_a_readable_message() {
    let (_server, mut d) = setup();
    let op = d.cloud.sign_in_with_link("bad", "a@b.co");
    let out = d.finish(op);
    assert!(!out.ok && out.error.contains("expired"));
}

#[test]
fn a_pasted_address_with_surrounding_space_is_sent_trimmed() {
    let (server, mut d) = setup();
    let sent = d.cloud.send_sign_in_link("  a@b.co \n");
    assert!(d.finish(sent).ok);
    let op = d.cloud.sign_in_with_link("code", " a@b.co ");
    assert!(d.finish(op).ok);
    let log = server.borrow();
    let body = log.log.iter().find(|(_, u, _)| u.contains("sendOobCode")).and_then(|(_, _, b)| b.as_ref()).expect("sendOobCode was sent");
    assert_eq!(body["email"], "a@b.co");
    let body = log.log.iter().find(|(_, u, _)| u.contains("signInWithEmailLink")).and_then(|(_, _, b)| b.as_ref()).expect("signInWithEmailLink was sent");
    assert_eq!(body["email"], "a@b.co");
}

#[test]
fn a_session_survives_a_restart() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    let mut again = Device::new(&server, Config::new(false, "linux", false));
    for k in d.store.keys() {
        again.store.set(&k, &d.store.get(&k).unwrap()).unwrap();
    }
    again.profile.load_or_new(&*again.store);
    again.cloud.boot(None);
    again.run(5.0);
    assert!(again.cloud.is_signed_in());
    assert_eq!(again.cloud.sync_status(), Status::Synced);
}

#[test]
fn deleting_a_recent_account_removes_the_document_and_signs_out() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    let op = d.cloud.start_account_deletion();
    assert!(d.finish(op).ok);
    assert!(server.borrow().docs.is_empty() && server.borrow().users.is_empty());
    assert!(!d.cloud.is_signed_in());
}

#[test]
fn deleting_a_stale_account_asks_for_a_fresh_link_first() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.run(600.0);
    let op = d.cloud.start_account_deletion();
    let out = d.finish(op);
    assert!(out.ok && out.needs_link);
    assert!(!server.borrow().docs.is_empty());
    let confirm = d.cloud.confirm_account_deletion("code");
    assert!(d.finish(confirm).ok);
    assert!(server.borrow().docs.is_empty());
    assert!(!d.cloud.is_signed_in());
}

#[test]
fn a_code_for_another_account_deletes_nothing() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.run(600.0);
    let op = d.cloud.start_account_deletion();
    d.finish(op);
    server.borrow_mut().users.clear();
    let wrong = d.cloud.confirm_account_deletion("bad");
    assert!(!d.finish(wrong).ok);
    assert!(!server.borrow().docs.is_empty());
}

#[test]
fn a_deletion_code_for_another_account_starts_syncing_that_account() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.run(600.0);
    let op = d.cloud.start_account_deletion();
    d.finish(op);
    let wrong = d.cloud.confirm_account_deletion("other");
    assert!(d.finish(wrong).error.contains("different account"));
    d.run(3.0);
    assert_eq!(server.borrow().docs.len(), 2);
}

#[test]
fn progress_made_while_a_deletion_waits_for_its_link_uploads_once_it_is_cancelled() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    d.run(600.0);
    let op = d.cloud.start_account_deletion();
    assert!(d.finish(op).needs_link);
    d.earn(2);
    d.run(20.0);
    let before = d.revision();
    d.cloud.cancel_account_deletion();
    d.run(3.0);
    assert!(d.revision() > before);
    let uid = server.borrow().docs.keys().next().unwrap().clone();
    assert_eq!(remote_profile(&server, &uid)["cars"], d.profile.doc["cars"]);
    assert!(!d.profile.has_unsynced());
}

#[test]
fn store_builds_ask_for_an_app_link_and_other_builds_a_pasted_code() {
    let server = Rc::new(RefCell::new(Server::default()));
    let mut phone = Device::new(&server, Config::new(false, "android", true));
    let op = phone.cloud.send_sign_in_link("a@b.co");
    phone.finish(op);
    let mut desktop = Device::new(&server, Config::new(false, "linux", false));
    let op = desktop.cloud.send_sign_in_link("a@b.co");
    desktop.finish(op);
    let log = server.borrow();
    let bodies: Vec<&Value> = log.log.iter().filter(|(_, u, _)| u.contains("sendOobCode")).map(|(_, _, b)| b.as_ref().unwrap()).collect();
    assert_eq!(bodies[0]["androidPackageName"], "tappa.game");
    assert!(bodies[0].get("linkDomain").is_some());
    assert!(bodies[1].get("androidPackageName").is_none() && bodies[1].get("linkDomain").is_none());
}

#[test]
fn an_opened_link_signs_in_with_the_code_it_carries() {
    let (_server, mut d) = setup();
    let sent = d.cloud.send_sign_in_link("a@b.co");
    assert!(d.finish(sent).ok);
    d.cloud.open_link("https://tappa.felixwu.me/sign-in?mode=signIn&oobCode=abc123&apiKey=k");
    d.run(3.0);
    assert!(d.cloud.is_signed_in());
    d.cloud.sign_out();
    d.cloud.open_link("https://tappa.felixwu.me/sign-in");
    d.run(1.0);
    assert!(!d.cloud.is_signed_in());
}

#[test]
fn an_app_link_wrapping_the_sign_in_link_signs_in_opened_or_pasted() {
    let wrapped = "https://tapparally.web.app/__/auth/links?link=https://tapparally.firebaseapp.com/__/auth/action?apiKey%3Dk%26mode%3DsignIn%26oobCode%3Dabc123%26continueUrl%3Dhttps://tappa.felixwu.me/sign-in%26lang%3Den";
    let (server, mut d) = setup();
    let sent = d.cloud.send_sign_in_link("a@b.co");
    assert!(d.finish(sent).ok);
    d.cloud.open_link(wrapped);
    d.run(3.0);
    assert!(d.cloud.is_signed_in());
    d.cloud.sign_out();
    let op = d.cloud.sign_in_with_link(wrapped, "a@b.co");
    assert!(d.finish(op).ok);
    let log = &server.borrow().log;
    let codes: Vec<&Value> = log.iter().filter(|(_, u, _)| u.contains("signInWithEmailLink")).map(|(_, _, b)| &b.as_ref().unwrap()["oobCode"]).collect();
    assert_eq!(codes, ["abc123", "abc123"]);
}

fn last_message(d: &Device) -> Option<String> {
    d.cloud.take_events().into_iter().rev().find_map(|e| if let Event::AccountMessage(m) = e { Some(m) } else { None })
}

#[test]
fn an_opened_link_that_is_spent_says_so() {
    let (_server, mut d) = setup();
    let sent = d.cloud.send_sign_in_link("a@b.co");
    assert!(d.finish(sent).ok);
    d.cloud.open_link("https://tappa.felixwu.me/sign-in?oobCode=bad");
    d.run(3.0);
    assert!(!d.cloud.is_signed_in());
    assert!(last_message(&d).unwrap().contains("expired or was already used"));
}

#[test]
fn a_link_opened_offline_keeps_its_code_for_the_next_sign_in() {
    let (server, mut d) = setup();
    let sent = d.cloud.send_sign_in_link("a@b.co");
    assert!(d.finish(sent).ok);
    server.borrow_mut().offline = true;
    d.cloud.open_link("https://tappa.felixwu.me/sign-in?oobCode=abc123");
    d.run(3.0);
    assert!(last_message(&d).unwrap().contains("No connection"));
    server.borrow_mut().offline = false;
    let op = d.cloud.sign_in_with_link("", "");
    assert!(d.finish(op).ok && d.cloud.is_signed_in());
}

#[test]
fn a_link_opened_on_another_device_asks_for_the_email_then_signs_in() {
    let (_server, mut d) = setup();
    d.cloud.open_link("https://tappa.felixwu.me/sign-in?oobCode=abc123");
    d.run(1.0);
    assert!(last_message(&d).unwrap().contains("email"));
    let op = d.cloud.sign_in_with_link("", "a@b.co");
    assert!(d.finish(op).ok && d.cloud.is_signed_in());
}

#[test]
fn anonymous_sign_in_stores_a_uid_and_token() {
    use game::cloud::{auth::Auth, net::{Rest, Tasks}};
    let server = Rc::new(RefCell::new(Server::default()));
    let store = Rc::new(MemStore::default());
    let auth = || Rc::new(Auth::new(Rc::new(Rest::new(Rc::new(Fake(server.clone())), Rc::default())), store.clone(), Rc::new(Config::new(false, "linux", false)), Rc::default(), Rc::default()));
    let a = auth();
    let mut tasks = Tasks::default();
    let op = tasks.spawn({ let a = a.clone(); async move { a.sign_in_anonymously().await } });
    for _ in 0..100 {
        tasks.poll();
    }
    assert!(op.take().unwrap().ok);
    assert!(a.is_signed_in());
    assert_eq!((a.uid().as_str(), a.id_token().as_str()), ("anon-0", "anon-id"));
    let restarted = auth();
    assert!(restarted.restore());
    assert_eq!(restarted.uid(), "anon-0");
}

#[test]
fn multiplayer_auth_signs_in_a_guest_then_returns_its_token() {
    let (server, mut d) = setup();
    assert!(d.cloud.multiplayer_auth().unwrap().is_none());
    for _ in 0..100 {
        if d.cloud.multiplayer_auth().unwrap().is_some() {
            break;
        }
        d.run(0.1);
    }
    let (_, token, uid) = d.cloud.multiplayer_auth().unwrap().expect("signed in as a guest");
    assert_eq!((token.as_str(), uid.as_str()), ("anon-id", "anon-0"));
    assert_eq!(server.borrow().log.iter().filter(|(_, url, _)| url.contains("accounts:signUp")).count(), 1);
    assert!(!d.cloud.is_signed_in(), "a multiplayer guest must not become the cloud-save account");
}

#[test]
fn multiplayer_auth_keeps_a_signed_in_account() {
    let (server, mut d) = setup();
    d.sign_in("a@b.co");
    assert_eq!(d.cloud.multiplayer_auth().unwrap().map(|(_, _, uid)| uid), Some("uid-a@b.co".into()));
    assert!(!server.borrow().log.iter().any(|(_, url, _)| url.contains("accounts:signUp")));
}

#[test]
fn multiplayer_auth_reports_a_failed_sign_in_once_and_then_tries_again() {
    let (server, mut d) = setup();
    server.borrow_mut().offline = true;
    assert!(d.cloud.multiplayer_auth().unwrap().is_none());
    d.run(0.1);
    assert!(d.cloud.multiplayer_auth().err().unwrap().contains("No connection"));
    server.borrow_mut().offline = false;
    d.now += 10.0;
    d.run(0.1);
    assert!(d.cloud.multiplayer_auth().unwrap().is_none());
    d.run(0.1);
    assert!(d.cloud.multiplayer_auth().unwrap().is_some());
}

#[test]
fn an_expired_guest_is_replaced_without_bothering_the_player() {
    let (server, mut d) = setup();
    d.cloud.multiplayer_auth().unwrap();
    d.run(1.0);
    server.borrow_mut().refuse_refresh = true;
    d.now += 3600.0;
    d.run(0.1);
    assert!(d.cloud.multiplayer_auth().unwrap().is_none());
    d.run(1.0);
    let (_, _, uid) = d.cloud.multiplayer_auth().unwrap().expect("a new guest");
    assert_eq!(uid, "anon-1");
}

#[test]
fn a_lobby_keeps_a_fresh_token_for_the_account_it_started_with() {
    let (server, mut d) = setup();
    d.cloud.multiplayer_auth().unwrap();
    d.run(1.0);
    let (_, token, uid) = d.cloud.multiplayer_auth().unwrap().expect("signed in as a guest");
    assert_eq!(d.cloud.multiplayer_token(&uid), Some(token));
    d.sign_in("a@b.co");
    d.now += 3600.0;
    d.run(0.1);
    assert_eq!(d.cloud.multiplayer_token(&uid), None, "an expired token is not handed out");
    d.run(1.0);
    assert_eq!(d.cloud.multiplayer_token(&uid), Some("id2".into()));
    assert_eq!(d.cloud.multiplayer_token("someone-else"), None);
    assert_eq!(server.borrow().log.iter().filter(|(_, url, _)| url.contains("accounts:signUp")).count(), 1);
}
