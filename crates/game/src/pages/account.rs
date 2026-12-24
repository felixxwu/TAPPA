//! The account page's link to the cloud: runs what the page asks for and shows back what the cloud says.

use super::confirm::{Action, ConfirmSpec};
use super::menus::Menus;
use super::settings::AccountModel;
use crate::cloud::{busy, net::Op, Event, Out};
use crate::persist::Persist;
use crate::Game;

pub enum Cmd {
    SendLink(String),
    SignIn(String, String),
    SyncNow,
    SignOut,
    StartDelete,
    ConfirmDelete(String),
    CancelDelete,
    KeepLocal,
    UseCloud,
    Later,
    ShowConflict,
    Wipe,
    Reboot,
}

#[derive(Clone, Copy, PartialEq)]
enum Tag {
    SendLink,
    Wipe,
    Other,
}

#[derive(Default)]
pub struct Driver {
    pub cmds: Vec<Cmd>,
    ops: Vec<(Tag, Op<Out>)>,
    message: String,
    wipe_done: Option<bool>,
    told_save_failing: bool,
}

pub fn save_failing() -> ConfirmSpec {
    ConfirmSpec {
        title: "Progress is not being saved".into(),
        body: "The game can't save on this device, so you may lose your progress when you close it. Free up some space. In a browser, also allow this site to store data.".into(),
        stats: Vec::new(),
        actions: vec![Action::new("OK", "ok")],
        default_index: 0,
        back_index: 0,
    }
}

pub fn wipe_failed() -> ConfirmSpec {
    ConfirmSpec {
        title: "Cloud save not cleared".into(),
        body: "Wiped on this device, but the cloud copy could not be cleared, so it may come back.".into(),
        stats: Vec::new(),        actions: vec![Action::new("OK", "wipe_failed")],
        default_index: 0,
        back_index: 0,
    }
}

pub fn delete_confirm() -> ConfirmSpec {
    ConfirmSpec {
        title: "Delete account?".into(),
        body: "This removes your cloud save and sign-in for good. We may email you a code to confirm.".into(),
        stats: Vec::new(),        actions: vec![Action::new("Cancel", "delete_no"), Action::new("Delete", "delete_yes")],
        default_index: 0,
        back_index: 0,
    }
}

pub fn drive(menus: &mut Menus, game: &mut Game, persist: &mut Persist) {
    let cmds = std::mem::take(&mut menus.account.cmds);
    for c in cmds {
        let cloud = &mut persist.cloud;
        let (tag, op) = match c {
            Cmd::SendLink(email) => (Tag::SendLink, cloud.send_sign_in_link(&email)),
            Cmd::SignIn(code, email) => (Tag::Other, cloud.sign_in_with_link(&code, &email)),
            Cmd::SyncNow => (Tag::Other, cloud.sync_now()),
            Cmd::StartDelete => (Tag::Other, cloud.start_account_deletion()),
            Cmd::ConfirmDelete(code) => (Tag::Other, cloud.confirm_account_deletion(&code)),
            Cmd::KeepLocal => (Tag::Other, cloud.resolve_keep_local()),
            Cmd::UseCloud => (Tag::Other, cloud.resolve_use_cloud()),
            Cmd::Wipe => (Tag::Wipe, persist.new_game(game)),
            Cmd::Reboot => {
                persist.reboot = true;
                continue;
            }
            Cmd::SignOut => {
                cloud.sign_out();
                continue;
            }
            Cmd::CancelDelete => {
                cloud.cancel_account_deletion();
                continue;
            }
            Cmd::Later => {
                cloud.resolve_later();
                continue;
            }
            Cmd::ShowConflict => {
                if let Some(s) = cloud.conflict() {
                    menus.show_conflict(&s.into());
                }
                continue;
            }
        };
        menus.account.message.clear();
        menus.account.ops.push((tag, op));
    }

    let ops = std::mem::take(&mut menus.account.ops);
    for (tag, op) in ops {
        let Some(out) = op.take() else {
            menus.account.ops.push((tag, op));
            continue;
        };
        if tag == Tag::Wipe {
            menus.account.wipe_done = Some(out.ok);
            continue;
        }
        menus.account.message = if out.needs_link {
            "Enter the code from your sign-in email.".into()
        } else if !out.ok {
            busy::failure_text(&out)
        } else if tag == Tag::SendLink {
            "Link sent. Check your email, then enter the code below.".into()
        } else {
            String::new()
        };
    }

    if menus.account.wipe_done.is_some() && !menus.busy_visible() {
        if menus.account.wipe_done.take() != Some(false) || !menus.show_wipe_failed() {
            persist.reboot = true;
        }
    }

    let mut events = std::mem::take(&mut persist.events);
    events.extend(persist.cloud.take_events());
    for e in events {
        match e {
            Event::ConflictDetected(s) => menus.show_conflict(&s.into()),
            Event::AuthLost(m) | Event::AccountMessage(m) => menus.account.message = m,
            _ => {}
        }
    }

    if game.profile.save_failing && !menus.account.told_save_failing {
        menus.account.told_save_failing = menus.show_save_failing();
    }

    let cloud = &persist.cloud;
    menus.set_account(AccountModel {
        signed_in: cloud.is_signed_in(),
        label: cloud.account_label(),
        status: cloud.status_message(),
        conflict: cloud.has_conflict(),
        deleting: cloud.is_deleting_account(),
        needs_code: cloud.deletion_needs_link(),
        message: menus.account.message.clone(),
        busy: !menus.account.ops.is_empty(),
        wiping: menus.account.ops.iter().any(|(t, _)| *t == Tag::Wipe),
        ..AccountModel::default()
    });
}
