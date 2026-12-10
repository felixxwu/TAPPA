# Multiplayer (peer-to-peer lobbies)

**Source:** `crates/net` (`lib.rs` the `Net` socket, `signaller.rs` the Firestore-polled matchbox signaller, `room.rs` codes and Firestore documents), `crates/game/src/world_systems/run/lobby.rs` (the pure lobby state machine), `run/remote.rs` (other players' poses, smoothed), `run/game/lobby_flow.rs` (a run played in a lobby), `run/game/spectate.rs` (watching others), `run/game/mp_menu.rs` + `pages/join_code.rs` (menus), `hud/chrome.rs` `paint_money` (the corner box), `crates/app/src/multiplayer.rs` (moves messages between the game and `net`, loads ghost cars), `crates/render/src/frame.rs` `set_player_ghost` + `crates/app/src/viewer.rs` `pose_players` (drawing them), `crates/game/src/cloud` `multiplayer_auth` (guest sign-in), `firestore.rules` (`rooms`).
**Tests:** `cargo test -p net`; `lobby.rs`, `remote.rs`, `join_code.rs` unit tests; `crates/game/tests/pages_mp.rs`, `run_lobby.rs`, `spectate.rs`, and the `multiplayer_auth_*` tests in `cloud.rs`.
**Plan:** `todo/2026-12-09-multiplayer.md`.

Up to 4 players (`lobby::MAX_PLAYERS`) drive the same rally run together, on web, desktop and phones. On a phone the room-code page raises the on-screen keyboard (`Shell::wants_keyboard`), whose letters arrive as `DeviceEvent::Text` on Android; a phone app sent to the background stops ticking, so its peers see it drop as a player who left.

## Flow
- Main → **Multiplayer** → **Create lobby** (a 4-character code from `ABCDEFGHJKLMNPQRSTUVWXYZ23456789`) or **Join lobby** (one `Row::Code` row: typed on a keyboard, or on a pad left/right move the cursor, up/down change its letter and Accept joins; `pages/join_code.rs`). While a lobby is being created or joined (`lobby_pending`, cleared on `NetEvent::Ready` or by the error's OK) the page says so and offers only Cancel, which sends `NetCmd::Leave`. In a lobby a third corner box reads `Lobby CODE · n`.
- The host picks a rally. The list only opens rallies the lowest-level member could race (`opponent_open` → `lobby_min_level`). Every guest gets an invite and picks their **own** car; one decline cancels it for all.
- Everyone builds identical stages from the host's seed (`systems.run_seed`). Each stage has its own generator (`Run::stage_rng`), so different draft picks never change later routes.
- Each roadmap's Start waits for everyone (`Ready` → `Go`).
- A finish or wreck reports to the host and switches to **spectating** the players still driving, with left/right to switch. The first finish starts a 30 s wait (`WAIT_S`); players still driving see "A player finished · 0:23 left" at the top (`lobby_wait_hud`, painted by `hud/live.rs`). When everyone is in, or the wait ends, the host sends `Result`; the stage is **cleared for everyone if anyone beat the target**. A player cleared by someone else gets the stage pay and XP but no fast bonus (`Run::group_clear`). A failed stage's retry / give-up is the host's call.
- A dropped connection counts as giving up. Quit run leaves the rally but not the lobby (`Msg::QuitRally`); the host quitting ends the rally for everyone. If the host leaves, the lobby ends.
- Spectating has no menu page: `Shell` sends left/right (arrows, d-pad) as `spec:prev`/`spec:next`, and `spectate_tick` drives the chase camera from `spectate_pose`: the watched player's `Track` sampled at `systems.net_now` (the app's clock, set by `Mp::step`), so it moves as smoothly as their ghost car. Poses carry `rpm`, `gear` and `hp` (serde-defaulted, so older poses still read), and `Shell::paint_hud` shows them on the dial while spectating. While waiting, the player's own car is braked and takes no damage (`run_finishing` covers `Screen::Waiting`), and a menu in a lobby never pauses the world (`hold_for_menu`). The spectate camera never shakes, and the idle orbit stays off while spectating (`Shell::photo_eye`), and the world streams around the camera, so it follows the watched player. The room-code page takes typed letters the same way (`type:<char>`).

## Network
- **Topology:** a star. Only the host connects to each guest, and the host relays poses (`Msg::Pose`, 15 Hz, unreliable channel). Everything else goes on the reliable channel as JSON `lobby::Msg`.
- **WebRTC** through `matchbox_socket`: browser WebRTC on web, the `webrtc` crate on native. It is vendored in `third_party/matchbox_socket` with two changes for the threaded web build (a bound relaxed so it compiles, and each packet copied out of shared memory before `RTCDataChannel.send`, which throws on shared buffers and so dropped every message), and `ws_stream_wasm` is vendored as rlib-only; see each folder's `VENDORED.md`. STUN only (Google's public server), no relay, so roughly 1 in 10 network pairs can't connect.
- **Signalling through Firestore** (`signaller.rs`):
  - `rooms/{CODE}` holds `host` (peer id), `host_uid`, `open` and `expireAt`.
  - `rooms/{CODE}/signals/*` hold `from`, `to`, `author`, `kind`, `payload`, `seq` and `expireAt`.
  - Each side polls `to == me` and deletes what it read, queueing a batch before deleting it (`take_batch`).
  - Polling runs every 0.5 s during a handshake, then 2 s on the host only while the lobby is open (not during a run). A connected guest stops polling.
- **Identity:** a signed-in player uses their account. Anyone else gets an anonymous Firebase account kept under `guest_auth.json` (`Auth::guest`), separate from cloud save, so a guest never syncs a save.
- **A hidden browser tab keeps playing while in a lobby.** A background tab gets no `requestAnimationFrame` and its timers slow to once a second, so `platform::window::hidden_ticker` runs a 16 ms timer in a small worker, whose messages wake the loop for a frame while `document.hidden`. `App::runs_hidden` (true in `play.rs` while `systems.lobby` is set) opts in; alone, a hidden tab still freezes as before.

## Firebase console (one-time, by hand)
1. Authentication → enable **Anonymous** sign-in.
2. Firestore TTL policy (in the Google Cloud console, Firestore → Time-to-live; a collection only appears there once a lobby has created it) on `expireAt` for the `rooms` and `signals` collection groups, so abandoned rooms clean themselves up.
