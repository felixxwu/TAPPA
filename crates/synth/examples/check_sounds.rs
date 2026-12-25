//! Reads the sound catalogue with the game's own parser, so `web_start.sh` can reject a row the game would panic on.

#[allow(dead_code)]
#[path = "../../game/src/audio/sounds.rs"]
mod sounds;

fn main() {
    if let Err(error) = sounds::read(&config::Catalogue::authored().sounds) {
        eprintln!("config/catalogue/sounds.json: {error}");
        std::process::exit(1);
    }
}
