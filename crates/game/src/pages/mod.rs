//! Menu pages as data on the `ui` tree: one file per page, each building its tree, attaching its nav and mapping presses to intents.

pub mod account;
pub mod common;
pub mod confirm;
pub mod conflict;
pub mod deliveries;
pub mod flow;
pub mod garage;
pub mod loading;
pub mod menus;
pub mod npc_dialogue;
pub mod pause;
pub mod rest_stop;
pub mod run;
pub mod settings;
pub mod store;
pub mod title;
pub mod tuning;
pub mod wreck;

use ui::nav::PageDef;

/// Every page with a default model, for the navigation check.
pub fn registry() -> Vec<PageDef> {
    vec![
        PageDef { id: "pause", build: pause::default_build },
        PageDef { id: "settings.list", build: settings::build_list },
        PageDef { id: "settings.audio", build: settings::build_audio },
        PageDef { id: "settings.display", build: settings::build_display },
        PageDef { id: "settings.camera", build: settings::build_camera },
        PageDef { id: "settings.schemes", build: settings::build_schemes },
        PageDef { id: "settings.controls", build: settings::build_controls },
        PageDef { id: "settings.dev", build: settings::build_dev },
        PageDef { id: "settings.account", build: settings::build_account },
        PageDef { id: "settings.reset", build: settings::build_reset },
        PageDef { id: "confirm", build: confirm::default_build },
        PageDef { id: "conflict", build: conflict::default_build },
        PageDef { id: "loading", build: loading::default_build },
        PageDef { id: "rest_stop.shop", build: rest_stop::default_build },
        PageDef { id: "rest_stop.upgrades", build: rest_stop::default_build_upgrades },
        PageDef { id: "store", build: store::default_build },
        PageDef { id: "tuning", build: tuning::default_build },
        PageDef { id: "deliveries", build: deliveries::default_build },
        PageDef { id: "run", build: run::default_build },
        PageDef { id: "wreck", build: wreck::default_build },
        PageDef { id: "garage", build: garage::default_build },
        PageDef { id: "npc_dialogue", build: npc_dialogue::default_build },
    ]
}
