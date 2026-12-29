//! Menu pages as data on the `ui` tree: one file per page, each building its tree, attaching its nav and mapping presses to intents.

pub mod account;
pub mod common;
pub mod confirm;
pub mod conflict;
pub mod finish;
pub mod loading;
pub mod menu_sound;
pub mod menus;
pub mod panels;
pub mod pause;
pub mod gift;
pub mod join_code;
pub mod results;
pub mod ready;
pub mod intro;
pub mod roadmap;
pub mod run;
pub mod settings;
pub mod spin;
pub mod stage_graph;
pub mod tickets;
pub mod tune;
pub mod wreck;

use ui::nav::PageDef;

pub fn registry() -> Vec<PageDef> {
    vec![
        PageDef { id: "pause", build: pause::default_build },
        PageDef { id: "settings.list", build: settings::build_list },
        PageDef { id: "settings.audio", build: settings::build_audio },
        PageDef { id: "settings.display", build: settings::build_display },
        PageDef { id: "settings.camera", build: settings::build_camera },
        PageDef { id: "settings.racing_line", build: settings::build_racing_line },
        PageDef { id: "settings.schemes", build: settings::build_schemes },
        PageDef { id: "settings.controls", build: settings::build_controls },
        PageDef { id: "settings.bindings", build: settings::build_bindings },
        PageDef { id: "settings.wheel", build: settings::build_wheel },
        PageDef { id: "settings.devices", build: settings::build_devices },
        PageDef { id: "settings.device", build: settings::build_device },
        PageDef { id: "settings.dev", build: settings::build_dev },
        PageDef { id: "settings.account", build: settings::build_account },
        PageDef { id: "settings.text", build: settings::build_text },
        PageDef { id: "settings.reset", build: settings::build_reset },
        PageDef { id: "tune", build: tune::default_build },
        PageDef { id: "confirm", build: confirm::default_build },
        PageDef { id: "conflict", build: conflict::default_build },
        PageDef { id: "loading", build: loading::default_build },
        PageDef { id: "run", build: run::default_build },
        PageDef { id: "list", build: common::list_default_build },
        PageDef { id: "wreck", build: wreck::default_build },
        PageDef { id: "join_code", build: join_code::default_build },
    ]
}
