//! `viewer --setup-wheel`: a console wizard that learns which raw axes are a racing wheel's steering and pedals and writes
//! `wheel.json` beside the game's other saved data. The learning itself is `game::input::wheel::Wizard`.

use game::input::wheel::{Step, Wizard, WHEEL_FILE};
use platform::input::{DeviceEvent, Gamepads};
use platform::storage::{godot_user_dir, Storage};
use std::sync::mpsc;
use std::time::Duration;

pub fn run() -> Result<(), String> {
    let mut pads = Gamepads::new();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for _ in std::io::stdin().lines() {
            if tx.send(()).is_err() {
                break;
            }
        }
    });
    let mut wizard = Wizard::new();
    println!("Racing wheel set-up. Keep this window in front and the wheel plugged in.\n");
    println!("{}", wizard.step().prompt());
    let mut events = Vec::new();
    loop {
        events.clear();
        pads.poll(&mut events);
        for e in &events {
            if let DeviceEvent::PadRawAxis { code, value, .. } = e {
                wizard.feed(code, *value);
            }
        }
        if rx.try_recv().is_ok() {
            match wizard.advance() {
                Ok(Step::Done) => {
                    let json = wizard.config().to_json();
                    Storage::new(godot_user_dir()).set(WHEEL_FILE, &json)?;
                    println!("\nSaved {WHEEL_FILE}:\n{json}\n\nStart the game; the wheel now steers directly.");
                    return Ok(());
                }
                Ok(step) => println!("OK.\n{}", step.prompt()),
                Err(why) => println!("{why}\n{}", wizard.step().prompt()),
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
