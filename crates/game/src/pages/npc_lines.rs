//! Everything the characters say: each conversation is a list of pages, with `%d` filled in from the game.

pub const WELCOME: [&str; 3] = [
    "Welcome to Hafren Forest. You'll be needing some wheels.",
    "You've got £%d to spend here, however you like.",
    "Buy a cheap car and fit it with upgrades, or just buy something quicker. Up to you.",
];

pub const FIRST_DRIVE: [&str; 2] = ["There's a delivery waiting to be picked up down the road.", "Follow the sat nav to the pick-up point."];

pub const DISPATCHER_GREETING: [&str; 2] = ["Morning! I've got %d delivery jobs on offer here.", "Take any of them and I'll pay you when you get it there."];

pub const RECIPIENT_THANKS: [&str; 2] = ["That's just what I was waiting for!", "I've got some things that need delivering myself, if you fancy another job."];

pub fn fill(pages: &[&str], n: i64) -> Vec<String> {
    pages.iter().map(|p| p.replacen("%d", &n.to_string(), 1)).collect()
}
