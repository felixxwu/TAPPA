//! Optional cloud save: the account and the one Firestore document per player. Async logic polled once per `tick`; the app supplies the transport, the clock and the file store.

pub mod auth;
pub mod busy;
pub mod codec;
pub mod net;
pub mod sync;

use crate::profile::Profile;
use crate::save::Store;
use auth::Auth;
use codec::Config;
use net::{Clock, Op, Rest, Tasks, Transport};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use sync::{ConflictSummary, Sync};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub ok: bool,
    pub error: String,
    pub state: String,
    pub network: bool,
    pub needs_link: bool,
}

impl Out {
    pub fn ok() -> Out {
        Out { ok: true, ..Out::default() }
    }
    pub fn fail(error: &str) -> Out {
        Out { error: error.into(), ..Out::default() }
    }
    pub fn state(ok: bool, state: &str, error: &str) -> Out {
        Out { ok, state: state.into(), error: error.into(), ..Out::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    StateChanged,
    ConflictDetected(ConflictSummary),
    ProfileReplaced,
    SignedIn(String),
    SignedOut,
    AuthLost(String),
    AccountMessage(String),
}

pub type Events = Rc<RefCell<Vec<Event>>>;

#[derive(Default)]
struct Manager {
    link_code: String,
    deleting_uid: String,
    document_deleted: bool,
    deletion_needs_link: bool,
}

struct Core {
    auth: Rc<Auth>,
    sync: Rc<Sync>,
    m: RefCell<Manager>,
    events: Events,
}

pub struct Cloud {
    core: Rc<Core>,
    profile: Rc<RefCell<Profile>>,
    tasks: Tasks,
    clock: Clock,
    seen_changes: u64,
    seen_flushes: u64,
    seen_sign_outs: u64,
    mp_sign_in: Option<Op<Out>>,
    mp_retry_at: f64,
    guest: Rc<Auth>,
}

impl Cloud {
    pub fn multiplayer_auth(&mut self) -> Result<Option<(codec::Config, String, String)>, String> {
        let auth = if self.core.auth.is_signed_in() { self.core.auth.clone() } else { self.guest.clone() };
        Ok(self.fresh_token(&auth)?.map(|token| (auth.config().clone(), token, auth.uid())))
    }

    pub fn multiplayer_token(&mut self, uid: &str) -> Option<String> {
        let auth = [&self.core.auth, &self.guest].into_iter().find(|a| a.is_signed_in() && a.uid() == uid)?.clone();
        self.fresh_token(&auth).ok().flatten()
    }

    pub fn forget_finished_sign_in(&mut self) {
        if self.mp_sign_in.as_ref().is_some_and(|op| op.take().is_some()) {
            self.mp_sign_in = None;
        }
    }

    fn fresh_token(&mut self, auth: &Rc<Auth>) -> Result<Option<String>, String> {
        if auth.is_signed_in() && auth.token_fresh() {
            return Ok(Some(auth.id_token()));
        }
        if let Some(op) = &self.mp_sign_in {
            let Some(out) = op.take() else { return Ok(None) };
            self.mp_sign_in = None;
            if !out.ok {
                return Err(out.error);
            }
        }
        if self.clock.get() < self.mp_retry_at {
            return Ok(None);
        }
        self.mp_retry_at = self.clock.get() + 5.0;
        if !auth.is_signed_in() {
            auth.restore();
        }
        let is_guest = Rc::ptr_eq(auth, &self.guest);
        let auth = auth.clone();
        self.mp_sign_in = Some(self.tasks.spawn(async move {
            if auth.is_signed_in() {
                let out = auth.ensure_fresh_token().await;
                let guest_expired = is_guest && !auth.is_signed_in();
                if !guest_expired {
                    return out;
                }
            }
            auth.sign_in_anonymously().await
        }));
        Ok(None)
    }

    pub fn new(transport: Rc<dyn Transport>, store: Rc<dyn Store>, cfg: Config) -> Cloud {
        let clock: Clock = Rc::new(Cell::new(0.0));
        let events: Events = Rc::default();
        let cfg = Rc::new(cfg);
        let rest = Rc::new(Rest::new(transport, clock.clone()));
        let profile = Rc::new(RefCell::new(Profile::default()));
        let auth = Rc::new(Auth::new(rest.clone(), store.clone(), cfg.clone(), clock.clone(), events.clone()));
        let guest = Rc::new(Auth::guest(rest.clone(), store.clone(), cfg.clone(), clock.clone()));
        let sync = Rc::new(Sync::new(profile.clone(), auth.clone(), rest, store, cfg, clock.clone(), events.clone()));
        Cloud { core: Rc::new(Core { auth, sync, m: RefCell::default(), events }), profile, tasks: Tasks::default(), clock, seen_changes: 0, seen_flushes: 0, seen_sign_outs: 0, mp_sign_in: None, mp_retry_at: 0.0, guest }
    }

    pub fn boot(&mut self, page_code: Option<String>) {
        let restored = self.core.auth.restore();
        let core = self.core.clone();
        match page_code.filter(|c| !c.is_empty()) {
            Some(code) => drop(self.tasks.spawn(async move { core.finish_link_from_page(code).await })),
            None if restored => drop(self.tasks.spawn(async move { core.sync.pull().await })),
            None => {}
        }
    }

    pub fn open_link(&mut self, url: &str) {
        if let Some(code) = auth::code_in_link(url) {
            let core = self.core.clone();
            drop(self.tasks.spawn(async move { core.finish_link_from_page(code).await }));
        }
    }

    pub fn resume(&mut self) {
        if self.core.auth.is_signed_in() {
            let core = self.core.clone();
            drop(self.tasks.spawn(async move { core.sync.pull().await }));
        }
    }

    pub fn tick(&mut self, profile: &mut Profile, now: f64) {
        self.clock.set(now);
        std::mem::swap(profile, &mut *self.profile.borrow_mut());
        let (changes, flushes) = {
            let p = self.profile.borrow();
            (p.changes, p.flushes)
        };
        if changes != self.seen_changes {
            self.seen_changes = changes;
            self.core.sync.request_push();
        }
        self.core.sync.land_held();
        let flush = flushes != self.seen_flushes;
        self.seen_flushes = flushes;
        if (flush && self.core.sync.flush()) || self.core.sync.due() {
            let sync = self.core.sync.clone();
            drop(self.tasks.spawn(async move { sync.pull().await }));
        }
        self.tasks.poll();
        let outs = self.core.auth.sign_outs.get();
        if outs != self.seen_sign_outs {
            self.seen_sign_outs = outs;
            self.core.on_signed_out();
        }
        std::mem::swap(profile, &mut *self.profile.borrow_mut());
    }

    pub fn idle(&self) -> bool {
        self.tasks.idle()
    }

    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.core.events.borrow_mut())
    }

    pub fn is_signed_in(&self) -> bool {
        self.core.auth.is_signed_in()
    }

    pub fn account_label(&self) -> String {
        if self.is_signed_in() { self.core.auth.s.borrow().email.clone() } else { "Not signed in".into() }
    }

    pub fn status_message(&self) -> String {
        if self.is_signed_in() { self.core.sync.st.borrow().status_message.clone() } else { String::new() }
    }

    pub fn sync_status(&self) -> sync::Status {
        self.core.sync.st.borrow().status
    }

    pub fn has_conflict(&self) -> bool {
        self.core.sync.st.borrow().conflict.is_some()
    }

    pub fn link_code(&self) -> String {
        self.core.m.borrow().link_code.clone()
    }

    pub fn deletion_needs_link(&self) -> bool {
        self.core.m.borrow().deletion_needs_link
    }

    pub fn is_deleting_account(&self) -> bool {
        !self.core.m.borrow().deleting_uid.is_empty()
    }

    pub fn set_suspended(&self, suspended: bool) {
        self.core.sync.st.borrow_mut().suspended = suspended;
    }

    pub fn set_may_land(&self, may_land: bool) {
        self.core.sync.st.borrow_mut().may_land = may_land;
    }

    pub fn sign_out(&mut self) {
        self.core.auth.sign_out();
    }

    pub fn conflict(&self) -> Option<ConflictSummary> {
        self.core.sync.conflict_summary()
    }

    pub fn resolve_later(&self) {
        self.core.sync.resolve_later();
    }

    pub fn cancel_account_deletion(&self) {
        self.core.cancel_account_deletion();
    }

    pub fn send_sign_in_link(&mut self, address: &str) -> Op<Out> {
        let (core, address) = (self.core.clone(), address.to_string());
        self.tasks.spawn(async move { core.auth.send_sign_in_link(&address, false).await })
    }

    pub fn sign_in_with_link(&mut self, code: &str, address: &str) -> Op<Out> {
        let (core, code, address) = (self.core.clone(), code.to_string(), address.to_string());
        self.tasks.spawn(async move { core.sign_in_with_link(&code, &address).await })
    }

    pub fn start_account_deletion(&mut self) -> Op<Out> {
        let core = self.core.clone();
        self.tasks.spawn(async move { core.start_account_deletion().await })
    }

    pub fn confirm_account_deletion(&mut self, code: &str) -> Op<Out> {
        let (core, code) = (self.core.clone(), code.to_string());
        self.tasks.spawn(async move { core.confirm_account_deletion(&code).await })
    }

    pub fn sync_now(&mut self) -> Op<Out> {
        let core = self.core.clone();
        self.tasks.spawn(async move { if core.auth.is_signed_in() { core.sync.pull().await } else { Out::fail("Not signed in.") } })
    }

    pub fn publish_local_wipe(&mut self) -> Op<Out> {
        let core = self.core.clone();
        self.tasks.spawn(async move { if core.auth.is_signed_in() { core.sync.push_wipe().await } else { Out::ok() } })
    }

    pub fn resolve_keep_local(&mut self) -> Op<Out> {
        let core = self.core.clone();
        self.tasks.spawn(async move { core.sync.resolve_keep_local().await })
    }

    pub fn resolve_use_cloud(&mut self) -> Op<Out> {
        let core = self.core.clone();
        self.tasks.spawn(async move { core.sync.resolve_use_cloud() })
    }
}

impl Core {
    async fn sign_in_with_link(&self, code: &str, address: &str) -> Out {
        let before = self.auth.uid();
        let waiting = self.m.borrow().link_code.clone();
        let result = self.auth.sign_in_with_link(if code.trim().is_empty() { &waiting } else { code }, address).await;
        if !result.ok {
            return result;
        }
        self.m.borrow_mut().link_code.clear();
        if !before.is_empty() && self.auth.uid() != before {
            self.sync.reset_for_account();
        }
        self.sync.pull().await;
        Out::ok()
    }

    async fn finish_link_from_page(&self, code: String) {
        if self.auth.s.borrow().pending_email.is_empty() {
            self.m.borrow_mut().link_code = code;
            self.events.borrow_mut().push(Event::AccountMessage("Enter the email address your link was sent to, then press Sign in.".into()));
            return;
        }
        let result = self.sign_in_with_link(&code, "").await;
        if result.network {
            self.m.borrow_mut().link_code = code;
        }
        self.events.borrow_mut().push(Event::AccountMessage(result.error));
    }

    async fn start_account_deletion(&self) -> Out {
        if !self.auth.is_signed_in() {
            return Out::fail("Not signed in.");
        }
        self.m.borrow_mut().deleting_uid = self.auth.uid();
        self.sync.stop().await;
        if self.auth.signed_in_recently() {
            return self.finish_account_deletion().await;
        }
        let email = self.auth.s.borrow().email.clone();
        let sent = self.auth.send_sign_in_link(&email, true).await;
        if !sent.ok {
            self.cancel_account_deletion();
            return sent;
        }
        self.m.borrow_mut().deletion_needs_link = true;
        self.events.borrow_mut().push(Event::StateChanged);
        Out { needs_link: true, ..Out::ok() }
    }

    async fn confirm_account_deletion(&self, code: &str) -> Out {
        let deleting = self.m.borrow().deleting_uid.clone();
        if deleting.is_empty() {
            return Out::fail("No account deletion in progress.");
        }
        let email = self.auth.s.borrow().email.clone();
        let result = self.auth.sign_in_with_link(code, &email).await;
        if !result.ok {
            return result;
        }
        if self.auth.uid() != deleting {
            self.m.borrow_mut().document_deleted = false;
            self.sync.reset_for_account();
            self.cancel_account_deletion();
            return Out::fail("That code is for a different account. Nothing was deleted.");
        }
        self.finish_account_deletion().await
    }

    fn cancel_account_deletion(&self) {
        let deleted = {
            let mut m = self.m.borrow_mut();
            m.deleting_uid.clear();
            m.deletion_needs_link = false;
            m.document_deleted
        };
        if !deleted {
            self.sync.restart();
        }
        self.events.borrow_mut().push(Event::StateChanged);
    }

    async fn finish_account_deletion(&self) -> Out {
        self.m.borrow_mut().deletion_needs_link = false;
        let doc = self.sync.delete_document().await;
        if !doc.ok {
            self.cancel_account_deletion();
            return doc;
        }
        self.m.borrow_mut().document_deleted = true;
        let gone = self.auth.delete_account().await;
        if !gone.ok {
            return gone;
        }
        self.m.borrow_mut().deleting_uid.clear();
        self.auth.sign_out();
        Out::ok()
    }

    fn on_signed_out(&self) {
        let link_code = self.m.borrow().link_code.clone();
        *self.m.borrow_mut() = Manager { link_code, ..Manager::default() };
        self.sync.reset_for_account();
        self.events.borrow_mut().push(Event::StateChanged);
    }
}
