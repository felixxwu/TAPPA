# Multiplayer (peer-to-peer lobbies)

**Status:** design, agreed with the user 2026-12-09. Not started.
**Depends on:** nothing unfinished. Needs two Firebase console steps done by the user (see "User actions").

## Why

Play the run with friends: everyone drives the same stages at the same time, sees the
others as live ghosts, and the lobby clears a stage if anyone in it beats the target.
It's co-op, and it adds no separate game mode.

## Goals

- Main menu → **Multiplayer** → **Create lobby** (gets a 4-character room code) or **Join lobby** (type the code).
- While in a lobby, a third box in the top-right corner beside money and level (`hud::chrome::paint_money`) reads e.g. `Lobby K7Q2 · 3`.
- Starting a rally in a lobby asks every member to accept and pick their **own** car; the run starts once all have.
- Everyone races the same stages (same seed), against the same target ghost, and sees the other players as see-through ghosts in real time.
- A stage waits for everyone to finish. The first finish starts a **30 s** timer, and anyone still driving when it runs out is stopped. **If any player beat the target, the whole lobby clears the stage.**
- Between stages, each player picks their own draft card. The next stage starts when everyone has picked.
- Web and desktop (macOS/Windows/Linux).

## Non-goals

- Phones (iOS/Android): deferred like other phone work. The menu item is hidden there and the networking crate isn't built for them.
- Collisions between players (they are ghosts), voice/text chat, player names, host migration, joining a run already under way, a relay (TURN) server.
- Anti-cheat. Each player's profile stays their own, as today.

## Anti-goals

- A run that only works when everyone is on the same network, or that silently hangs when someone drops. A peer that disconnects must count as "gave up" and never block the lobby.
- Single-player getting slower or behaving differently. With no lobby, the game must run exactly as today.

## Decisions (user)

1. **Own cars; the rally list only offers rallies every member has unlocked**, i.e. `opponent_open` judged against the **lowest** `run_level()` in the lobby (`run/game.rs` → `opponent_open`, `car_level`).
2. **Transport:** WebRTC data channels through the `matchbox_socket` crate (0.15; browser WebRTC on wasm, `webrtc` crate on native), so the game code is the same on both.
3. **Meeting point (signalling): Firestore**, on the existing `tapparally` project. Cloudflare Durable Objects was turned down because they need a $5/month plan.
4. Waiting for others: 30 s from the first finish. Upgrades: each player picks their own.

## Approaches considered (signalling)

| | Trade-off | |
|---|---|---|
| Cloudflare Worker + Durable Object per room | Live websocket, matchbox speaks its protocol as is, clean join/leave. A new service at $5/month. | rejected |
| **Firestore room documents, polled** | Free, already set up. We write a matchbox signaller ourselves; no live push on native, so it polls; drops are detected over the peer connections, not by the server. | **chosen** |
| matchbox's own Rust server on a VPS / Fly.io | No code, but another host to run. | rejected |

## Design

### Networking crate: `crates/net` (new)

Pure-ish crate, wasm + desktop only (`cfg(not(any(target_os = "android", target_os = "ios")))` on the dependency in `app`).

- **Signaller over Firestore.** Implements `matchbox_socket`'s custom signaller trait (`Signaller` / `SignallerBuilder`; **verify the exact trait in 0.15 first**, see Risks). It talks to Firestore through the REST helpers already in `crates/game/src/cloud/codec.rs` (`document`, `fields_of`, `string_field`, …) and `platform::http::request`, the same HTTP path cloud save uses on web and native.
- **Firestore layout:**
  - `rooms/{CODE}`: `host` (uid), `created`, `expireAt` (now + 6 h), `open` (bool, false while a run is on).
  - `rooms/{CODE}/signals/{auto}`: `from`, `to` (uid or `*` for a join announcement), `kind` (`join` / `offer` / `answer` / `ice` / `leave`), `payload` (string), `expireAt`.
  - A player polls `signals where to == me` (plus `*` join notices) and deletes each one after reading it.
- **Polling cost** (Firestore free tier is 50k reads/day): a player polls every 0.5 s only while they are connecting to someone. Once connected, only the **host** keeps polling, every 2 s, to catch new joiners, and only while the lobby is open (not during a run). `ponytail:` fixed intervals; adaptive back-off if the read quota ever bites.
- **Identity.** Players that aren't signed in get a Firebase **anonymous** account: one `accounts:signUp` REST call with an empty body, the token kept like a normal sign-in in `cloud/auth.rs`. Its uid is the player's id in the room and lets the rules pin writes to their author. Players already signed in use their uid.
- **Room codes:** 4 characters from `ABCDEFGHJKLMNPQRSTUVWXYZ23456789` (no 0/O/1/I), so about a million codes. Create with a REST create-if-absent (`documents?documentId=CODE` fails when it exists), and pick another code on collision.
- **ICE:** Google's public STUN server only. About 1 in 10 home network pairs won't connect without a relay; the join screen says "Couldn't reach <n> player(s)" rather than hanging. A relay can be added later with no design change.
- **Max 4 players** (3 remote ghosts), my call to bound draw calls and bandwidth.

**Topology: star, not full mesh** (decided while planning). Only the host connects to each guest, and the host relays poses. That way only the host needs to keep polling Firestore for joiners, and a guest stops polling once connected.

**Same stages despite different draft picks** (found while planning). `Run::rng` feeds both the stage builder and the draft shuffle, so different picks would give players different routes. Each stage gets its own RNG from `(seed, stage)` (`Run::stage_rng`).

### Lobby protocol (host-authoritative)

The host's game decides everything shared: members, the rally, the seed, the countdown, the 30 s timer, stage results. Others send requests and follow the host's messages. Messages are a small `serde` enum sent as JSON. Reliable channel for control, unreliable channel for `Pose`.

- `Hello { level, version }` → host replies `Lobby { members: [(uid, level)] }` to everyone whenever it changes. Protocol version mismatch → "Update the game to join".
- `Propose { opponent, seed }` (host) → each member shows a popup: Accept → `Screen::Cars` to pick their car → `Accept { car }`, or Decline → `Decline`. One decline cancels the rally for everyone, and the lobby stays together.
- `Start` once all have accepted: every game calls `run_start(car, opponent)` with `systems.run_seed = Some(seed)` (`run/game.rs` → `run_seed`, which already honours the override), so routes, weather, coins and the target ghost are identical.
- Each roadmap's "Start stage" sends `Ready { stage }`. The host sends `Go { stage }` when all are ready, and every game starts its countdown on receipt (a ~50 ms spread is acceptable).
- During `Phase::Driving`: `Pose { stage, t, pos, rot, speed, steer }` at 15 Hz on the unreliable channel.
- On crossing the line: `Finished { stage, total_s }`. On a wreck with no retry, or Quit run from pause: `GaveUp { stage }`. A peer whose connection drops counts as `GaveUp`.
- Host: the first `Finished` starts the 30 s timer. When everyone is in (or the timer ends), it sends `Result { stage, cleared }` where `cleared` = any `total_s <= target`. Players still driving at the timeout are stopped where they are.
- Draft: each picks locally, then `Ready { stage+1 }`, and the next `Go` follows the roadmap flow above.
- `Leave`. If the **host** leaves, the lobby ends for everyone (no migration; `ponytail:` add migration if it annoys).

### Run flow changes (`crates/game/src/world_systems/run/`)

A new `lobby: Option<Lobby>` beside `run` in `WorldSystems`. A pure state machine (`run/lobby.rs`): messages in → state and outgoing messages out, no IO. The `game` crate stays network-free, and `app` moves messages between `net` and `Lobby`. With `lobby == None`, every code path is today's.

- **Rally list** (`Screen::Opponents`): with a lobby, only the host gets the list and `opponent_open` uses the lobby's minimum level. Others see "Waiting for the host to pick a rally".
- **Spectating** (user): in a lobby, a wreck does **not** open the wreck/failed screen. The player sends `GaveUp` and the camera switches to the chase camera on another player still driving (the existing chase camera, `camera/chase.rs`, pointed at that player's interpolated ghost pose). Left/right cycles between the players still driving. The HUD shows "Spectating · Player N", that player's delta and the 30 s timer once it runs. When the spectated player finishes or drops, it moves to the next one still driving. My call: a player who **finishes** also spectates while waiting, rather than staring at their stopped car. When nobody is left driving, or the timer ends, `Result` arrives and the normal screens follow.
- **Finish → Replay → Cleared/Failed**: after `Screen::Finish`, spectate (above) until `Result`. Then the existing screens follow, with the group result deciding cleared/failed in place of the player's own. A wreck in a lobby skips the wreck screen and goes straight to spectating.
- **Pay when the group clears** (my call): every member gets that stage's pay and XP. The fast bonus only counts a player's own time under the target, so 0 if they were slower. Coins and stunts are their own, as today.
- **Failed / retries**: with no one under the target, the host's `Run::retries_left` decides, and Retry / Give up is the host's choice, sent as `Retry` or `Over`. Others see the result and follow.
- **Victory:** each member wins the opponent's car into their own garage if they don't own it.
- Quitting a run in a lobby takes you out of that run (`GaveUp` for every remaining stage) but keeps you in the lobby.

### Rendering other players

- `Player::sync_ghost` (`app/src/play.rs`) and `World::set_ghost_source` / `render::car::Car::ghost` handle one ghost today. Generalise to the pace ghost **plus** up to 3 player ghosts, each its own model loaded by car id, drawn with the same see-through pass (`GHOST_ALPHA`).
- Each remote pose is drawn 100 ms in the past, interpolated between the two surrounding packets. Wheels sit at rest height and spin from `speed`; front wheels turn by `steer`. `ponytail:` no faked body motion (`GhostBody`) for players.
- Minimap: each player as an arrow in a colour distinct from the pace ghost's blue (`hud/minimap_paint.rs`).
- P overlay: a "player ghosts" row (count, tris, draws). No LODs (cars are exempt). Each ghost adds the same draw calls the pace ghost does.

### Menus

- Main screen: a **Multiplayer** entry (`run/game.rs`, beside "Free roam"), hidden on iOS/Android.
- Multiplayer page (list page, keyboard + gamepad via the existing list-page nav): **Create lobby**, **Join lobby**. In a lobby: the code, the player count, **Leave lobby**.
- Join: a 4-slot code entry. Keyboard types; gamepad/arrow keys move between slots with left/right and cycle characters with up/down; Enter joins. Gets a nav test (`crates/game/tests/pages.rs`) per `features/menu-navigation.md`.
- Corner box: `paint_money` gains an optional third box `Lobby CODE · n` left of the level box, at `theme::BODY` size.
- Errors (bad code, room full, can't connect, host left) show as the existing popup style.

## User actions

1. Firebase console → Authentication → enable **Anonymous** sign-in.
2. Firebase console → Firestore → TTL policy on `expireAt` for the `rooms` and `signals` collection groups, so abandoned rooms delete themselves for free.
3. Rules deploy happens through the existing `deploy-rules` job once `firestore.rules` changes:
   - `rooms/{code}`: create if signed in and `host == auth.uid` and the code matches `^[A-HJ-NP-Z2-9]{4}$`. Read if signed in. Update/delete only by the host.
   - `rooms/{code}/signals/{id}`: create if `from == auth.uid` and payload < 16 KB. Read/delete if `to == auth.uid` or `to == '*'`.

## Testing

- `lobby.rs` unit tests: a wreck in a lobby spectates the next player still driving (not `Screen::Failed`), left/right cycles, and it moves on when that player finishes; minimum-level gating; one decline cancels; `Result.cleared` when any time beats the target and not otherwise; the 30 s timer stops stragglers; a dropped peer counts as gave up; host leaving ends the lobby.
- Two `Lobby`s plus two `Game`s wired through an in-memory transport (no network): both build the same stage from the shared seed, and a stage cleared by one advances both.
- `net`: room-code alphabet, Firestore signal encode/decode, using the same codec helpers cloud save tests use.
- Single-player regression: the existing `run.rs` / `run_level.rs` / `pages.rs` suites must pass unchanged.
- Manual: two browser tabs, then web plus native.

## Risks to settle first (step 1 of the plan)

- **matchbox 0.15 custom signaller:** confirm the trait shape lets a polled, non-websocket signaller drive it. If not, fall back to running two `RtcPeerConnection`s through `web-sys` on web and `webrtc` on native behind one small trait. That's more code, so tell the user before switching.
- **Native async runtime:** `webrtc` needs tokio. Check it runs on a background thread without touching the game loop, and how much it adds to compile time and binary size.
- **Web build:** compiles with the pinned `wasm-bindgen = 0.2.104` and `web-sys` 0.3.81 (matchbox asks for `^0.2` / `^0.3.22`, so it should).

## Left to the builder

Exact message structs and field names, the join-screen layout within the UI rules (18 px multiples), which file in `app` owns the `net` ↔ `Lobby` pump, and the wording of waiting and error text. Add `features/multiplayer.md` and its index entry, and point `rally-runs.md` at it.
