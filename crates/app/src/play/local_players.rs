//! Split screen: players joining and leaving on this machine, and the pane each one gets.

use super::Player;
use crate::link::attach_seat;
use crate::present;
use crate::seats::{self, Seat};
use game::world_systems::run::game::mp_menu::KeyboardShare;
use game::Game;
use platform::input::DeviceEvent;

fn slot_labels(first: Option<seats::Device>, seated: impl Iterator<Item = seats::Device>, joining: Option<seats::Device>) -> Vec<String> {
    let settled: Vec<_> = first.into_iter().chain(seated).collect();
    let shared = settled.iter().chain(&joining).any(|d| *d == seats::Device::KeyboardLeft);
    settled.iter().map(|d| d.label(shared)).chain(joining.map(|d| format!("{} · joining", d.label(shared)))).collect()
}

fn keyboard_share(devices: &[seats::Device], can_add: bool) -> KeyboardShare {
    if devices.contains(&seats::Device::KeyboardLeft) {
        KeyboardShare::Shared
    } else if can_add && devices.contains(&seats::Device::Keyboard) {
        KeyboardShare::Offered
    } else {
        KeyboardShare::Unavailable
    }
}

fn remove_last_player(game: &mut Game, joining: &mut seats::SeatLoad, seated: &mut Vec<Seat>, first: &mut Option<seats::Device>) -> bool {
    if joining.take().is_some() {
        return false;
    }
    let Some(seat) = seated.pop() else {
        *first = None;
        return false;
    };
    game.lobby_left(&seat.id);
    true
}

fn update_local_slots(game: &mut Game, slots: Vec<String>, share: KeyboardShare) -> bool {
    if game.systems.local_slots == slots && game.systems.keyboard_share == share {
        return false;
    }
    game.systems.local_slots = slots;
    game.systems.keyboard_share = share;
    true
}

impl Player {
    fn window_size(&self) -> (u32, u32) {
        self.window.as_ref().map_or((1, 1), |w| (w.inner_size().width.max(1), w.inner_size().height.max(1)))
    }

    pub(super) fn split_active(&self) -> bool {
        !self.seats.is_empty() && self.first.play.as_ref().is_some_and(|p| p.game.systems.run().is_some() || p.game.systems.invited())
    }

    pub(super) fn keyboard_shared(&self) -> bool {
        self.split_active() && self.seats.iter().any(|s| s.player.device == Some(seats::Device::KeyboardLeft))
    }

    pub(super) fn split_changed(&mut self) -> bool {
        let (split, shared) = (self.split_active(), self.keyboard_shared());
        if (split, shared) == (self.was_split, self.was_shared) {
            return false;
        }
        if shared != self.was_shared && self.first.device.is_none_or(seats::Device::is_keyboard) {
            self.first.controls.release_all();
            if let Some(g) = &mut self.gfx {
                g.shell.let_go_of_keys();
            }
        }
        (self.was_split, self.was_shared) = (split, shared);
        for s in &mut self.seats {
            s.player.controls.release_all();
            s.shell.let_go_of_keys();
        }
        true
    }

    pub(super) fn relayout(&mut self) {
        let panes = if self.split_active() { 1 + self.seats.len() } else { 1 };
        let rects = seats::pane_rects(panes, self.window_size());
        let Some(g) = self.gfx.as_mut() else { return };
        let size = (rects[0][2].max(1), rects[0][3].max(1));
        g.world.fit_window(size);
        g.present.set_source(&g.gpu.device, g.world.renderer.color_view(), g.world.size);
        g.shell.set_window(size);
        for (s, r) in self.seats.iter_mut().zip(rects.iter().skip(1)) {
            s.resize(&g.gpu, *r);
        }
    }

    pub(super) fn claim_seat(&mut self, ev: &DeviceEvent) -> bool {
        let active = self.first.play.as_ref().is_some_and(|p| p.game.systems.local_join && p.game.systems.lobby().is_some_and(|l| l.is_host()));
        let lobby_count = self.first.play.as_ref().and_then(|p| p.game.systems.lobby()).map(|l| l.count());
        let can_add = seats::can_add_seat(self.seats.len(), lobby_count) && self.seat_rx.is_none();
        let loading = self.seat_rx.as_ref().map(|(d, _)| *d);
        let claimed = |d| self.first.device == Some(d) || loading == Some(d) || self.seats.iter().any(|s| s.player.device == Some(d));
        let Some((dev, claim)) = seats::join_request(ev, active, claimed, can_add) else { return false };
        if !claim {
            return true;
        }
        let play = self.first.play.as_ref().unwrap();
        if self.first.device.is_none() {
            self.first.device = Some(dev);
            return true;
        }
        self.seat_files.get_or_insert_with(platform::share_loads);
        let car = play.game.config.get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        self.seat_rx = Some((dev, seats::load_parts(self.opts.paths.clone(), self.opts.files.clone(), car, play.game.shared.clone())));
        true
    }

    pub(super) fn manage_seats(&mut self, now_s: f64) {
        let window = self.window_size();
        let (Some(play), Some(gfx)) = (self.first.play.as_mut(), self.gfx.as_ref()) else { return };
        play.game.systems.can_split = cfg!(not(any(target_os = "ios", target_os = "android")));
        let host = play.game.systems.lobby().is_some_and(|l| l.is_host());
        let mut changed = false;
        if !host {
            self.seat_rx = None;
            self.seat_files = None;
            if !self.seats.is_empty() || self.first.device.is_some() {
                self.seats.clear();
                self.first.device = None;
                changed = true;
            }
        }
        if std::mem::take(&mut play.game.systems.local_remove) {
            changed |= remove_last_player(&mut play.game, &mut self.seat_rx, &mut self.seats, &mut self.first.device);
        }
        let ready = self.seat_rx.as_ref().and_then(|(d, rx)| rx.try_recv().ok().map(|r| (*d, r)));
        if let Some((device, parts)) = ready {
            self.seat_rx = None;
            let rects = seats::pane_rects(2 + self.seats.len(), window);
            let car = play.game.config.get("level_car_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let id = format!("local{}", self.seats.len() + 2);
            match parts.and_then(|p| Seat::new(&gfx.gpu, gfx.format, p, id.clone(), device, &car, rects[rects.len() - 1])) {
                Ok(mut seat) => {
                    if let (Some(l), Some(guest)) = (play.game.systems.lobby(), seat.player.game_mut()) {
                        let (code, host_id) = (l.code().to_string(), l.me().to_string());
                        guest.systems.enter_lobby(game::world_systems::run::lobby::Lobby::guest(&code, &id, &host_id));
                        guest.lobby_joined(&host_id);
                        if self.sound.is_some() {
                            attach_seat(guest);
                        }
                        self.seats.push(seat);
                        changed = true;
                    }
                }
                Err(e) => platform::warn(&format!("local player: {e}")),
            }
        }
        let joining = self.seat_rx.as_ref().map(|(d, _)| *d);
        let slots = slot_labels(self.first.device, self.seats.iter().filter_map(|s| s.player.device), joining);
        let devices: Vec<_> = self.first.device.into_iter().chain(self.seats.iter().filter_map(|s| s.player.device)).chain(joining).collect();
        let can_add = joining.is_none() && seats::can_add_seat(self.seats.len(), play.game.systems.lobby().map(|l| l.count()));
        if update_local_slots(&mut play.game, slots, keyboard_share(&devices, can_add)) {
            changed = true;
        }
        let shared = self.was_shared;
        for s in &mut self.seats {
            s.sync(&gfx.gpu, &self.opts.paths, now_s, shared);
        }
        if self.split_changed() || changed {
            if let Some(p) = self.first.play.as_mut() {
                p.game.systems.run_rev += 1;
            }
            self.relayout();
        }
    }

    pub(super) fn draw_split_screen(&mut self, period_s: f64, dt: f64, seconds: f32) {
        let rects = seats::pane_rects(1 + self.seats.len(), self.window_size());
        let (Some(gfx), Some(play)) = (&mut self.gfx, &self.first.play) else { return };
        gfx.present.soft = gfx.shell.softens_world();
        for s in &mut self.seats {
            s.shell.feed_period(period_s as f32);
            s.frame(&gfx.gpu, dt, seconds);
            s.present.soft = s.shell.softens_world();
        }
        let mut enc = gfx.gpu.device.create_command_encoder(&Default::default());
        gfx.world.draw_game(&play.game, seconds, &mut enc);
        for s in &mut self.seats {
            if let Some(game) = s.player.game() {
                s.world.draw_game(game, seconds, &mut enc);
            }
        }
        let primary_ui = |p: &mut wgpu::RenderPass<'_>| gfx.shell.draw(p);
        let seat_uis: Vec<_> = self.seats.iter().map(|s| move |p: &mut wgpu::RenderPass<'_>| s.shell.draw(p)).collect();
        let mut panes = vec![present::Pane { present: &gfx.present, rect: rects[0], ui: &primary_ui }];
        for ((s, ui), r) in self.seats.iter().zip(&seat_uis).zip(&rects[1..]) {
            panes.push(present::Pane { present: &s.present, rect: *r, ui });
        }
        present::finish_panes(&gfx.gpu, enc, &gfx.surface, &panes);
    }
}

#[cfg(test)]
mod local_slot_tests {
    use super::*;
    use crate::play::{idle_player, test_game, Play};
    use platform::input::PadButton;

    #[test]
    fn the_first_slot_marks_the_menu_changed() {
        let mut game = test_game();
        assert!(update_local_slots(&mut game, vec!["Keyboard".into()], KeyboardShare::Unavailable));
        assert_eq!(game.systems.local_slots, ["Keyboard"]);
        assert!(!update_local_slots(&mut game, vec!["Keyboard".into()], KeyboardShare::Unavailable));
        assert!(update_local_slots(&mut game, vec!["Keyboard".into()], KeyboardShare::Offered), "room to share the keyboard changes the page too");
    }

    #[test]
    fn a_slot_label_names_only_the_device() {
        assert_eq!(seats::Device::Keyboard.label(false), "Keyboard");
        assert_eq!(seats::Device::Pad(1).label(false), "Controller 2");
    }

    #[test]
    fn a_player_still_loading_takes_the_next_slot() {
        use seats::Device::{Keyboard, Pad};
        assert_eq!(slot_labels(Some(Keyboard), [Pad(0)].into_iter(), Some(Pad(1))), ["Keyboard", "Controller 1", "Controller 2 · joining"]);
        assert_eq!(slot_labels(Some(Keyboard), [].into_iter(), None), ["Keyboard"]);
    }

    #[test]
    fn sharing_the_keyboard_names_the_halves_from_the_moment_the_second_player_joins() {
        use seats::Device::{Keyboard, KeyboardLeft, Pad};
        assert_eq!(slot_labels(Some(Keyboard), [].into_iter(), Some(KeyboardLeft)), ["Keyboard (right)", "Keyboard (left) · joining"]);
        assert_eq!(slot_labels(Some(Pad(0)), [Keyboard, KeyboardLeft].into_iter(), None), ["Controller 1", "Keyboard (right)", "Keyboard (left)"]);
    }

    #[test]
    fn the_keyboard_is_offered_for_sharing_while_one_player_holds_it_and_a_slot_is_free() {
        use seats::Device::{Keyboard, KeyboardLeft, Pad};
        assert_eq!(keyboard_share(&[], true), KeyboardShare::Unavailable);
        assert_eq!(keyboard_share(&[Pad(0)], true), KeyboardShare::Unavailable);
        assert_eq!(keyboard_share(&[Pad(0), Keyboard], true), KeyboardShare::Offered);
        assert_eq!(keyboard_share(&[Pad(0), Keyboard], false), KeyboardShare::Unavailable);
        assert_eq!(keyboard_share(&[Keyboard, KeyboardLeft], true), KeyboardShare::Shared);
    }

    #[test]
    fn two_players_on_one_keyboard_each_drive_their_own_car_and_the_first_gets_it_all_back_after_the_rally() {
        use game::input::{ACCELERATE, HANDBRAKE};
        let Some((_gpu, seat)) = seats::test_seat(seats::Device::KeyboardLeft) else { return };
        let mut player = idle_player();
        player.first.device = Some(seats::Device::Keyboard);
        player.seats.push(seat);
        player.first.play = Some(Play::new(test_game()));
        let key = |code: &str, pressed| DeviceEvent::Key { code: code.into(), pressed };
        let offer = |player: &mut Player, on: bool| {
            crate::play::offer_rally(&mut player.first.play.as_mut().unwrap().game, on);
            assert!(player.split_changed());
        };
        player.hear(key("KeyW", true));
        assert_eq!(player.first.controls.strength(ACCELERATE), 1.0, "the whole keyboard is the first player's until the split");
        offer(&mut player, true);
        assert_eq!(player.first.controls.strength(ACCELERATE), 0.0, "a key held across the split does not stick");
        player.hear(key("KeyW", true));
        player.hear(key("Slash", true));
        let read = |p: &Player| [ACCELERATE, HANDBRAKE].map(|a| (p.first.controls.strength(a), p.seats[0].player.controls.strength(a)));
        assert_eq!(read(&player), [(0.0, 1.0), (1.0, 0.0)]);
        offer(&mut player, false);
        assert_eq!(read(&player), [(0.0, 0.0), (0.0, 0.0)]);
        player.hear(key("KeyW", true));
        assert_eq!(read(&player)[0], (1.0, 0.0));
    }

    #[test]
    fn the_first_device_to_press_in_the_hosts_lobby_takes_the_first_slot() {
        let mut player = idle_player();
        let mut game = test_game();
        game.systems.local_join = true;
        player.first.play = Some(Play::new(game));
        let press = DeviceEvent::PadButton { pad: 1, button: PadButton::South, pressed: true };
        assert!(!player.claim_seat(&press), "no lobby yet, so the press is an ordinary one");
        player.first.play.as_mut().unwrap().game.systems.enter_lobby(game::world_systems::run::lobby::Lobby::host("ABCD", "me"));
        assert!(player.claim_seat(&press));
        assert_eq!(player.first.device, Some(seats::Device::Pad(1)));
        assert!(player.claim_seat(&press), "a second press is still not an ordinary one");
        assert!(player.seat_rx.is_none(), "and brings in nobody else");
    }

    #[test]
    fn a_key_let_go_after_the_rally_ended_is_not_still_held_in_the_next_one() {
        use game::input::ACCELERATE;
        let Some((_gpu, seat)) = seats::test_seat(seats::Device::Keyboard) else { return };
        let mut player = idle_player();
        player.first.device = Some(seats::Device::Pad(0));
        player.seats.push(seat);
        player.first.play = Some(Play::new(test_game()));
        let offer = |player: &mut Player, on: bool| {
            crate::play::offer_rally(&mut player.first.play.as_mut().unwrap().game, on);
            assert!(player.split_changed());
        };
        let key = |pressed| DeviceEvent::Key { code: "KeyW".into(), pressed };
        offer(&mut player, true);
        player.hear(key(true));
        assert_eq!(player.seats[0].player.controls.strength(ACCELERATE), 1.0);
        offer(&mut player, false);
        player.hear(key(false));
        offer(&mut player, true);
        assert_eq!(player.seats[0].player.controls.strength(ACCELERATE), 0.0);
    }

    #[test]
    fn removing_the_last_player_calls_off_one_still_loading_before_anyone_seated() {
        let mut game = test_game();
        let (_loader, rx) = std::sync::mpsc::channel();
        let (mut joining, mut seated, mut first) = (Some((seats::Device::Pad(0), rx)), Vec::new(), Some(seats::Device::Keyboard));
        remove_last_player(&mut game, &mut joining, &mut seated, &mut first);
        assert!(joining.is_none(), "the loading player is dropped");
        assert_eq!(first, Some(seats::Device::Keyboard), "the first player keeps their slot");
        remove_last_player(&mut game, &mut joining, &mut seated, &mut first);
        assert_eq!(first, None);
    }
}
