//! What the game's first scene does at boot: the benchmark scenes by web query, else the world (a new one the first time).

#[derive(Clone, Debug, PartialEq)]
pub enum Boot {
    VtfProbe,
    Replay,
    World { new_world: bool },
}

pub fn boot(web: bool, query: &str, has_world: bool) -> Boot {
    if web && query.contains("vtf=1") {
        Boot::VtfProbe
    } else if web && query.contains("replay=1") {
        Boot::Replay
    } else {
        Boot::World { new_world: !has_world }
    }
}
