//! `viewer --setup-wheel`: a console wizard that learns which raw axes are a racing wheel's steering, pedals and buttons, and saves the mapping.

use game::input::wheel::{Step, Wizard, WHEEL_FILE};
use platform::input::{DeviceEvent, Gamepads};
use platform::storage::{save_dir, Storage};
use std::sync::mpsc;
use std::time::Duration;

fn finish(wizard: &Wizard, step: Step) -> Result<bool, String> {
    if step != Step::Done {
        println!("OK.\n{}", step.prompt());
        return Ok(false);
    }
    let json = wizard.config().to_json();
    Storage::new(save_dir()).set(WHEEL_FILE, &json)?;
    println!("\nSaved {WHEEL_FILE}:\n{json}\n\nStart the game; the wheel now steers directly and its buttons work in menus and for gears.");
    Ok(true)
}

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
            match e {
                DeviceEvent::PadRawAxis { code, value, .. } => wizard.feed(code, *value),
                DeviceEvent::PadRawButton { code, pressed: true, .. } => match wizard.press(code) {
                    Ok(Some(step)) => {
                        println!("Got {code}.");
                        if finish(&wizard, step)? {
                            return Ok(());
                        }
                    }
                    Ok(None) => {}
                    Err(why) => println!("{why}\n{}", wizard.step().prompt()),
                },
                _ => {}
            }
        }
        if rx.try_recv().is_ok() {
            match wizard.advance() {
                Ok(step) => {
                    if finish(&wizard, step)? {
                        return Ok(());
                    }
                }
                Err(why) => println!("{why}\n{}", wizard.step().prompt()),
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
