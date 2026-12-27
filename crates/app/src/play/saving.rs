//! Saves what is on screen: F9 snapshots for debugging, photos, and the picture and summary an unattended run ends with.

use super::{later, Player};

pub(super) type Notice = (&'static str, String);

fn notice(done: &'static str, failed: &'static str, result: Result<String, String>) -> Notice {
    match result {
        Ok(detail) => (done, detail),
        Err(e) => {
            platform::warn(&format!("{failed}: {e}"));
            (failed, e)
        }
    }
}

impl Player {
    #[cfg(target_arch = "wasm32")]
    pub(super) fn save_snapshot(&mut self) {
        let (Some(p), Some(view)) = (&self.first.play, &self.first.view) else { return };
        let state = view.world.capture(&p.game, ((platform::now_ms() - self.start_ms) / 1000.0) as f32).to_string();
        self.saved_rx = Some(later(async move {
            let sent = platform::post("/state", state).await;
            notice("State sent", "State not sent", sent.map(|()| "?state=state.json".into()))
        }));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn save_snapshot(&mut self) {
        let (Some(p), Some(view)) = (&self.first.play, &self.first.view) else { return };
        let dir = std::path::PathBuf::from(format!("snapshots/{}", platform::unix_s() as u64));
        let v = &p.game.car.vehicle;
        let mut state = format!("tick {}\ntransform {:?}\nlinear_velocity {:?}\nangular_velocity {:?}\nspin_angle {:?}\n", p.game.tick_no, v.transform, v.linear_velocity, v.angular_velocity, p.game.car.drivetrain.spin_angle);
        for (i, (params, wheel)) in v.params.iter().zip(&v.wheels).enumerate() {
            state += &format!("wheel {i} params {params:?}\nwheel {i} state {wheel:?}\n");
        }
        let inputs: String = p.log.iter().map(|t| t.0.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ") + "\n").collect();
        let png = {
            let rgba = pollster::block_on(view.world.renderer.read_color());
            crate::shot::encode_png(view.world.size.0, view.world.size.1, &rgba)
        };
        let frame = view.world.capture(&p.game, ((platform::now_ms() - self.start_ms) / 1000.0) as f32).to_string();
        let written = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join("state.json"), frame))
            .and_then(|_| std::fs::write(dir.join("state.txt"), state))
            .and_then(|_| std::fs::write(dir.join("inputs.txt"), inputs))
            .and_then(|_| std::fs::write(dir.join("screenshot.png"), png));
        let Some(view) = &mut self.first.view else { return };
        match written {
            Ok(()) => {
                println!("snapshot saved to {}", dir.display());
                view.shell.banner.show("Snapshot saved", &dir.display().to_string());
            }
            Err(e) => {
                eprintln!("snapshot failed: {e}");
                view.shell.banner.show("Snapshot failed", &e.to_string());
            }
        }
    }

    pub(super) fn save_photo(&mut self) {
        let (Some(g), Some(view)) = (&self.gfx, &self.first.view) else { return };
        let (width, height) = view.shell.window;
        let look = render::bloom::Look::from_config(&config::Config::defaults());
        let pixels = render::present::picture(&g.gpu, view.world.renderer.color_view(), view.world.size, (width, height), look);
        self.saved_rx = Some(later(async move {
            let saved = platform::pictures::save(&crate::shot::encode_png(width, height, &pixels.await));
            notice("Photo saved", "Photo failed", saved)
        }));
    }

    pub(super) fn report_saved(&mut self) {
        let Some((title, detail)) = self.saved_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.saved_rx = None;
        let Some(view) = &mut self.first.view else { return };
        view.shell.banner.show(title, &detail);
    }

    pub(super) fn finish(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(path), Some(view)) = (&self.opts.screenshot, &self.first.view) {
            let rgba = pollster::block_on(view.world.renderer.read_color());
            let png = crate::shot::encode_png(view.world.size.0, view.world.size.1, &rgba);
            match std::fs::write(path, png) {
                Ok(()) => println!("wrote {path}"),
                Err(e) => eprintln!("{path}: {e}"),
            }
        }
        if let Some(p) = &self.first.play {
            let v = &p.game.car.vehicle;
            println!("ticks {} speed {:.1} m/s at {:.1} {:.1} {:.1}", p.game.tick_no, v.linear_velocity.length(), v.transform.origin.x, v.transform.origin.y, v.transform.origin.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_is_announced_as_failed_with_its_reason() {
        assert_eq!(notice("Sent", "Not sent", Ok("here".into())), ("Sent", "here".to_string()));
        assert_eq!(notice("Sent", "Not sent", Err("HTTP 404".into())), ("Not sent", "HTTP 404".to_string()));
    }
}
