# Mobile / Touch Controls

**Source:** `scripts/mobile_controls.gd` (`class_name MobileControls`, extends
`CanvasLayer`). Node `MobileControls` (layer 3, above the HUD) in `level_view.tscn`.

**Tests:** `tests/headless/test_mobile_controls.gd`, `tests/headless/test_web_fullscreen.gd`

> **Sibling overlay:** `scripts/photo_mode_controls.gd` (`PhotoModeControls`) is a
> separate, smaller touch overlay built only while Photo Mode is active — it follows the
> raw-touch/pointer-index idiom described in this file but has its own widgets (move and
> look thumbsticks, altitude and zoom buttons, back/hide) and its own gestures (look-drag, pinch-zoom).
> See [camera.md](camera.md) → *Photo Mode camera* → *On-screen touch controls* for the
> full writeup; it is **not** covered by the tests or code below.

On-screen touch controls for phones, with **six selectable schemes** chosen on the
title screen's Settings page (see [menus.md](menus.md)) and persisted per-player.

## Schemes (`MobileControls.SCHEME_*`)

`SCHEMES` holds the display name + how-to for each, **in the order the Settings page
lists them** — which is deliberately *not* id order: `DEFAULT_SCHEME`
(`BUTTONS_GAS_BRAKE`) is listed first, so the option the game starts on is the one at
the top of the picker. The `SCHEME_*` ids are the persisted values and must stay
stable (a save profile stores the id, not the row position), so the array carries an
explicit `"id"` field and is **never indexed by id** — read `entry["id"]`. Ids still
cover `0 .. SCHEMES.size() - 1`, which is what `_scheme_from_save` clamps against.

Listed below in **display order**:

| Id | Scheme | Steering | Throttle / Brake |
|----|--------|----------|------------------|
| 1 | `BUTTONS_GAS_BRAKE` (default) | left/right steer buttons | GAS + BRAKE pedals |
| 0 | `SLIDER_GAS_BRAKE` | bottom-left slider | GAS + BRAKE pedals |
| 2 | `SLIDER_BRAKE_AUTO` | bottom-left slider | **auto gas** + BRAKE |
| 3 | `BUTTONS_BRAKE_AUTO` | left/right steer buttons | **auto gas** + BRAKE |
| 4 | `SIMPLE_LR_AUTO` | tap left/right half | **auto gas**; **both halves = brake** |
| 5 | `TILT_GAS_BRAKE` | tilt the phone (accelerometer) | GAS + BRAKE pedals |

**Auto gas** = full throttle held *unless braking* — `accelerate` is pressed
whenever the brake isn't (in the simple scheme, "braking" is both halves at once).

The chosen scheme is stored in the **save profile** under
`MobileControls.SETTING_KEY` (`"mobile_control_scheme"`) via `Save.set_setting`, and
read in `_ready` (`_scheme_from_save`, clamped to a valid id). It's a per-player
preference, **not** a `config::Config` field. `set_scheme(id)` switches at runtime
(releasing anything held first) and rebuilds the overlay. Picking a scheme in the
**in-run pause menu** calls this **live**: the `SettingsMenu.scheme_changed` signal is
wired (by `pause_menu.gd` → `_on_scheme_changed`) to the scene's `MobileControls.set_scheme`, so the on-screen
controls rebuild the instant you choose a layout rather than only on the next run. (The
title-screen Settings page has no live controls, so there it just saves.)

## Behavior

- **Free-look touches.** `owns_point(pos)` says whether a touch lands on any control (the slider or a button region). The chase camera's free look takes only touches that land on none of them (see [camera.md](camera.md) › *Free look*), so in the `SIMPLE_LR_AUTO` scheme, whose halves cover the whole screen, there is no touch look.
- **Drives existing input actions.** All schemes press the same actions as the
  keyboard via `Input.action_press/release` (`accelerate`, `brake_reverse`,
  `steer_left`, `steer_right`, plus `nitrous` — see below), so `car.gd` needs no touch
  awareness. See [controls.md](controls.md).
- **Per-scheme layout.** `_compute_rects` lays the active scheme's hit regions out
  as fractions of the viewport (re-laid-out on `size_changed`): a right-hand pedal
  stack (BRAKE at the bottom, GAS above when present; the column is
  `game.toml` `mobile_pedal_band_frac` of the screen height, split between the two),
  and on the left either the
  steering **slider**, two **steer buttons**, or full-height **left/right halves**
  (simple scheme). `_build` creates only the panels the scheme uses.
- **Big hit box, small button.** The digital touch regions in `_rects` (gas/brake,
  steer_left/steer_right, the simple halves) tile **edge-to-edge with no gap
  between neighbours** and bleed all the way to the screen's outer edges — maximum
  touch tolerance, right up to the bezel. The drawn button is a smaller inset of
  its own region (`_visual_rect`, applied in `_layout`), which is what supplies
  the *visible* gap between buttons instead of a gap in the actual touch geometry.
  The NOS button is the one exception: it stays tightly capped to its own drawn
  size (see its own comment in `_compute_rects`) since a bled-out hit box would
  eat into the steering cluster or the pedal column. Each button's face is pure
  black with the house hard, zero-blur drop shadow (`UITheme.CARD_SHADOW_COLOR` /
  `card_shadow_offset()`, drawn as a sibling `ColorRect` behind the face — the
  same trick `CardCarousel` uses for its absolute-positioned cards, since these
  panels aren't laid out by a Container either) — see
  [ui-design-system.md](ui-design-system.md).
- **Steering slider** (schemes 0/2). Touching inside it **captures** that pointer
  (`_slider_owner`); the thumb X sets analog steer via `_steer_from_x`
  ([-1 .. +1], centre = straight). Lifting the finger clears the owner so steering
  **springs back to centre**. Strength is fed in via `Input.action_press(action,
  strength)`, so a half-thrown slider gives half steering.
- **Steer buttons** (1/3) press `steer_left`/`steer_right` at full strength. The pair spans `game.toml` `mobile_steer_width_frac` of the screen width (capped at `mobile_steer_max_px`), split evenly, bled to the left edge; widened from 36% to half the screen on 2026-11-24 (Felix's ask).
- **Simple left/right** (4): one side steers that way; **both sides at once is the
  brake** (and suppresses steering); throttle is automatic otherwise.
- **Tilt** (5): `tilt_steer(TiltInput.gravity(), tilt_sensitivity, tilt_deadzone)`
  maps the device roll (screen-space X gravity, normalised per g, past a deadzone) to
  analog steer — roll the phone's right-hand edge down and it steers right, like a
  wheel. `tilt_steer` is a pure static so the maths are unit-testable without a
  sensor; getting a reading at all is `TiltInput`'s job — see
  "Where the tilt reading comes from" below.
- **Multitouch.** Raw `InputEventScreenTouch`/`Drag` are handled directly (indexed
  by pointer), so steering and a pedal register simultaneously. Mouse events also
  drive the controls (index -1) for desktop testing. **On the web none of that is
  used**: the overlay rebuilds its pressed state each frame from the browser's own
  list of pointers down, because mobile browsers drop `touchend` — see
  "Stuck-touch recovery" below.
  A press for a pointer index we *still* think is down proves its release was dropped
  (a finger can't press twice without lifting), so `_press` clears that index — and
  frees the slider if it owned it — before handling the new press. Without that, a lost
  slider release pins steering permanently: `_press` only captures the slider when
  `_slider_owner` is `null`.
- **NOS button** (all six schemes, conditional). A narrow button — in Rust (`touch.rs` →
  `compute_layout`) as tall as the GAS button and on its row (or the brake's when there is no GAS),
  a fraction of a pedal wide, `w * 0.01` to its left (Godot: half a pedal tall) — sited immediately **left of the pedal column**,
  pressing the `nitrous` action while held — **and the `accelerate` action with it**.
  There is no scenario where you want nitrous held without throttle (the sim refuses to
  deliver or drain off-throttle), and the two buttons are adjacent, so requiring a second
  thumb would just make the boost feel broken. `_apply_actions` ORs the two regions rather
  than writing the throttle, so releasing NOS leaves a separately-held GAS untouched.
  It exists **only when nitrous is fitted to
  the driven car** (`GameConfig.has_nitrous()`, the same gate the HUD gauge and the sim
  use — see [nitrous.md](nitrous.md)); `_has_nitrous_button()` is the predicate, and
  `_build` creates the panel from it. Per-scheme anchoring (`_compute_rects`):

  | Scheme | Anchor | Notes |
  |--------|--------|-------|
  | 0 / 1 / 5 (gas pedal present) | left of **GAS** | top-aligned with the gas pedal |
  | 2 / 3 (auto gas, no gas pedal) | left of **BRAKE** | nothing to sit left of otherwise |
  | 4 `SIMPLE_LR_AUTO` (no pedals at all) | the slot a **bottom pedal would occupy** | keeps it in the same screen corner |

  Two hazards the layout deliberately handles:
  - **It must never eat steering.** Its width is capped by the gap between the pedal
    column and the steering cluster (the slider's right edge, or the right steer
    button's), so it can't overlap either; on an absurdly narrow viewport where that
    gap closes it is **dropped** rather than drawn over the steering
    (`_MIN_NITROUS_W`).
  - **Scheme 4's halves cover the whole lower screen**, so the NOS rect necessarily
    sits *inside* one of them. `_button_region` therefore tests `"nitrous"` **first**,
    ahead of `simple_left`/`simple_right` — get that order wrong and the button
    silently steers instead of firing nitrous.

  Nitrous is fitted **per car** and a car swap raises no signal, so
  `_sync_nitrous_button()` (called from `_timed_process`) polls `has_nitrous()` each
  frame and rebuilds when it flips — releasing a held `nitrous` first, so a boost can't
  survive into a car that has none. That's why the button tracks the *car*, not just
  the scheme.
- Held actions are tracked in `_action_held` so they only press/release on
  transitions; `_release_all()` (on scheme switch + `_exit_tree`) clears everything
  so no phantom input lingers.

## Where the tilt reading comes from

**Source:** `scripts/tilt_input.gd` (`class_name TiltInput`), owned by
`MobileControls._tilt` and installed lazily by `_build()` the first time the TILT
scheme is selected (so the other five never pay for a 60 Hz sensor stream).
`TiltInput.gravity()` returns gravity in **screen space, pointing down**, in m/s² —
x is the screen's horizontal axis, so a phone rolled right-edge-down reads positive.

Reading a phone's tilt fails silently in two different ways, and the TILT scheme hit
**both** — it did nothing at all on either platform until this was wired up:

- **Native (Android / iOS): Godot's sensors are off by default.** The project
  settings `input_devices/sensors/enable_gravity` and `…/enable_accelerometer`
  default to **false**, and with them unset `Input.get_gravity()` returns
  `Vector3.ZERO` forever. `project.godot` now sets both — deleting those lines kills
  tilt steering again with no other symptom. Godot already rotates Android sensor
  values into the current display orientation, so its X is the screen's X.
  `get_accelerometer()` is used as a fallback for a device with no composite gravity
  sensor (at rest it reads the same vector, just noisier).
- **Web: Godot has no sensor support at all.** `get_gravity()` is hardcoded to zero
  on the web export ([godot-proposals#2526](https://github.com/godotengine/godot-proposals/issues/2526)
  is still open), so `TiltInput` reads the browser's own `deviceorientation` events
  through `JavaScriptBridge` (`_TILT_JS`) and publishes them on the same **push +
  pull, sequence-numbered, type-checked** plumbing as the touch watchdog above, for
  the same reasons. Three things the JS has to get right:
  - `deviceorientation` is used rather than `devicemotion` because beta/gamma are
    angles with a spec'd sign, whereas `accelerationIncludingGravity` is negated on
    iOS relative to everyone else. Gravity in device axes is
    `(cos β·sin γ, −sin β, −cos β·cos γ)`.
  - beta/gamma are reported in the device's **natural (portrait) frame** whatever the
    screen is doing, so the vector is rotated by `screen.orientation.angle` into
    screen space — the game is played in landscape, where the steering axis is the
    device's natural **Y**, not X. (The legacy `window.orientation` fallback uses the
    opposite sign, hence the negation on that branch.)
  - **iOS 13+** only delivers the events after `DeviceOrientationEvent.requestPermission()`,
    and only asks when called from inside a user gesture — so the JS asks on `touchend`/`click`
    (a touch's `pointerdown` isn't a gesture) and unhooks once a request gets an answer.

  Both hosts are https (a secure context is required). In a **cross-origin iframe**
  (itch.io embeds the game in one) the default permissions policy blocks the sensor
  unless the embedder sets `allow="accelerometer; gyroscope"` on the iframe — nothing
  fixable from in here, which is why the debug readout distinguishes "no feed" from
  "level".

**If a device steers the wrong way**, flip `tilt_invert` (`config::Config`) — one flag,
applied in `_poll_tilt`. Which sign a platform reports its roll with is settled by the
platform (the Screen Orientation API and legacy iOS disagree; Godot's own sensor axes
are undocumented on the negation), so this is deliberately a config escape hatch
rather than something to re-derive in code.

With `mobile_controls_debug` on, the readout gains a second line while the TILT scheme
is active — `tilt=<browser|sensor|none> g=<vector> steer=<value>` — which says in one
screenshot whether the phone is feeding anything at all and which source won.

## When it appears

`_active = mobile_controls_force or DisplayServer.is_touchscreen_available()`.
On non-touch devices the layer is hidden and its input/process are disabled, so
desktop keyboard play is unchanged.

**Hidden under menus.** Every menu (the title menu the game boots into, pause,
rest stop, map, stats, wrecked page) pauses the tree, so `_sync_paused` (run from
`_notification` on `NOTIFICATION_PAUSED` / `UNPAUSED`, and once in `_ready`) hides the
overlay while paused and shows it again on resume. It toggles an inner `Overlay` Control
(`_overlay()`, which every widget is parented to) rather than the layer's own `visible`,
because photo mode writes that (`photo_mode_host.gd`), and the two must never
fight. Going in, it also releases every held action and forgets the tracked pointers,
since a finger lifted while paused sends its release to a layer that isn't listening. On the web export `is_touchscreen_available()`
reflects the browser's touch support, so it is true on phones and false on ordinary
desktops. (The game uses `stretch/mode="viewport"`, so the *internal* viewport's
logical height is always the fixed `DisplayStretch.DESIGN_HEIGHT` regardless of device
— viewport width can't distinguish phone from desktop, which is why touch availability
is the detection signal.)

## Web fullscreen + landscape

**Source:** the `WebFullscreen` autoload (`scripts/web_fullscreen.gd`).

The game is authored landscape (`display/window/handheld/orientation =
sensor_landscape`), but a mobile browser first loads the canvas at the page's
current (often portrait) size, and browsers only allow fullscreen from a user
gesture. `WebFullscreen` handles this **globally** (it's an autoload, so it works
in every scene — the title, the garage, AND while driving, not just the HQ):

- It tracks the window orientation (polling `DisplayServer.window_get_size()` each
  frame, the same robustness trick `DisplayStretch` uses since `size_changed` can
  be missed on some web configs).
- While the viewport is **portrait** it shows a full-screen "TAP TO PLAY / rotate
  your phone to landscape" overlay (`CanvasLayer` at layer 512, above every
  in-game/menu layer) whose full-rect `Button` provides the gesture — a tap
  anywhere, or `ui_accept` from keyboard/gamepad (it grabs focus, per the menu
  navigability rules). Pressing it calls `request_fullscreen()`.
- `request_fullscreen()` requests canvas fullscreen **only when portrait**
  (idempotent when already landscape, so it never disturbs desktop or an embedder
  like itch.io that auto-presents fullscreen — re-requesting there would flip it to
  portrait). The export's `head_include` (`export_presets.cfg`) then runs
  `screen.orientation.lock('landscape')` on the `fullscreenchange` event.
- The overlay is driven purely by orientation — hidden the moment we're landscape,
  and **re-shown whenever the page falls back to portrait** (browser reopened after
  being closed, fullscreen exited mid-drive), not only at boot.

It deliberately does **not** gate on `DisplayServer.is_touchscreen_available()`,
which can report false on Android Chrome and previously left the game stuck in
portrait — a portrait web viewport is itself the mobile signal (desktop windows are
landscape). `request_fullscreen()` logs `[rally] requesting fullscreen…` to the
browser console for on-device debugging (chrome://inspect). The whole autoload is
inert off the web build. iPhone Safari supports neither the Fullscreen API nor
orientation lock, so there the effective fallback is "Add to Home Screen" / rotating
the device.

## First-run pick (pre-rally gate)

## Related config

`mobile_controls_force` (force the controls on for testing on desktop/in the
editor), `mobile_controls_debug` (on-device readout of the touch input path — see
"Stuck-touch recovery" below), `tilt_sensitivity`, `tilt_deadzone`, `tilt_invert`
(the TILT scheme). See [configuration.md](configuration.md).

## Stuck-touch recovery (web)

**Source:** `mobile_controls.gd` → `_install_touch_watchdog`, `_TOUCH_WATCHDOG_JS`,
`_on_pointer_sync`, `_poll_live_pointers`, `_adopt_live_pointers`,
`_apply_live_pointers` (primary), plus `_on_touch_sync`, `_poll_live_touches`,
`_adopt_live_touches`, `_reconcile_pointers` (fallback).

Mobile browsers sometimes never deliver the `touchend` for a finger lifted while
other fingers are still down, so a pedal or steer button stays held and the car
drives itself. Godot can't fix this from its side: the engine's web input layer only
reads `evt.changedTouches`, never `evt.touches` — the browser's authoritative list of
fingers **currently down** — so a dropped release leaves `_pointers` /
`_slider_owner` populated with no event that could ever clear them
(`platform/web/js/libs/library_godot_input.js` → `godot_js_input_touch_cb`, which also
confirms `touch.identifier` is passed straight through as the Godot touch index, and
that `preventDefault()` is called so no compatibility mouse events are generated).

### The primary path: the browser's pointer list IS the state

On the web the overlay no longer *reconciles* engine input — it **replaces** it.
`_input` returns immediately once a snapshot is live, and `_apply_live_pointers`
rebuilds `_pointers` / `_slider_owner` from scratch every frame out of the browser's own
list of pointers currently down. Press, drag *and* release come from one source, so a
dropped `touchend` can't leave anything held: the finger is simply absent from the next
snapshot. Nothing is remembered across frames except which ids were present last frame
(`_seen_pointers`, so a **fresh** id may capture the steering slider while an id already
down is mid-drag and may not).

- A one-time `JavaScriptBridge.eval` (`_TOUCH_WATCHDOG_JS`) registers **capture-phase**
  listeners on **`window` and `document`**, so nothing downstream can hide an event
  from us and no assumption is made about the page.
- **Pointer Events** (`pointerdown` / `pointermove` / `pointerup` / `pointercancel`)
  are the primary stream. They are a *separate browser code path* from touch events, so
  a dropped `touchend` doesn't affect them, and unlike a bare "everything is up" signal
  they carry **positions** — which is what makes them sufficient to drive the whole
  overlay. They cover a real mouse too, so desktop testing with `mobile_controls_force`
  rides the same path.
- Positions are published **normalised to the canvas rect** (`0..1`) and GDScript
  multiplies by `get_viewport().get_visible_rect().size` — the same rect
  `_compute_rects` lays the hit regions out against. The mapping is exact because
  `DisplayStretch` sets `content_scale_aspect = IGNORE`, so the logical frame fills the
  canvas with no letterboxing. The rect is cached in JS (re-measuring per `pointermove`
  would force a layout on every frame of a drag) and refreshed on
  `resize`/`orientationchange`/`scroll`/`fullscreenchange` — and on every `pointerdown`,
  so a missed invalidation self-heals on the next touch.
- Payload format is `"<ok>|id:x:y;id:x:y…"`. **`ok=0`** means the canvas couldn't be
  measured (not found, zero-sized); GDScript then sets `_live_pointers` back to `null`
  and stands the primary path down rather than hit-test meaningless coordinates.

### The cross-check, and the fallback

- **Touch events still feed two things.** Whenever one fires, `evt.touches` prunes any
  *touch-type* pointer the browser no longer lists. `pointerId` can't be mapped onto a
  touch identifier, but both coordinates come from the same finger on the same device,
  so **proximity** (32 px) is an exact match in practice — this is what heals a
  `pointerup` that never arrived. And if the browser has no Pointer Events at all, the
  touch list *becomes* the positioned snapshot (`sawPointer` picks which stream
  populates it).
- The **id-only snapshot is kept as a fallback** (`__rallyTouchIds` /
  `_reconcile_pointers`), used only when no positioned snapshot exists. It drops any
  tracked pointer missing from the live set and recentres the slider if its owner
  vanished; index -1 is the mouse and never appears in a touch list, so it's excluded.
- Backgrounding the page (`blur` / `pagehide` / `visibilitychange`) clears everything,
  since that ends every touch with no per-id event to observe.

### Plumbing rules

- Each snapshot reaches GDScript by **two independent paths**, because neither is worth
  betting the controls on alone and together they cost almost nothing: a **push** (JS
  calls `window.godotPointerSync(seq, data)` / `window.godotTouchSync(seq, ids)`,
  `JavaScriptBridge.create_callback` — the engine's documented JS → GDScript mechanism)
  and a **pull** (`_poll_live_pointers` / `_poll_live_touches` read
  `window.__rallyPointerSeq` / `__rallyPointerData` and `__rallyTouchSeq` /
  `__rallyTouchIds` back through the `window` wrapper once a frame). The `seq` counters
  make them idempotent, so whichever arrives first wins and the other is a no-op.
- `_timed_process` polls, rebuilds/reconciles, and only *then* applies actions, so a
  dead pointer never reaches the car's input actions.
- Both readers are **type-checked, not blind-converted**. A GDScript error raised in
  either would abort its caller — and if that caller is `_timed_process`, then
  `_apply_actions` never runs and every held action *freezes*, which is a stuck button
  by a different route. They must fail by doing nothing. The JS mirrors this: every call
  into the bridge is wrapped in `try`, so a throw can't kill a DOM handler.
- Diagnostics: `console.log` on install, plus one `print` when a snapshot path first
  feeds through (naming which one) — visible over `chrome://inspect`, the same on-device
  route `WebFullscreen` uses. Gated on the watchdog actually being installed, so
  headless tests driving the same seam stay quiet. For anything more, set
  **`mobile_controls_debug`** (below).

Everything is inert off the web build: with no snapshot, `_live_pointers` and
`_live_touches` stay `null`, the engine event path stays in charge, and reconciliation
is a no-op — "no snapshot" is deliberately not treated as "no fingers down".

### On-device debug readout

`Config.data.mobile_controls_debug` (off by default) draws a one-line readout in the
top-left: whether the `window` bridge resolved, **which** snapshot is in charge
(`pointers` / `touch-ids` / `events`), both sequence numbers, how many pointers the
**browser** thinks are down, and what the overlay is holding as a result. It exists
because this failure only ever reproduces on a real phone — with it on, one screenshot
says which link in the chain is broken.

### Three earlier attempts, and why they failed

Worth keeping, because all three failures are easy to reintroduce.

**Attempt 1 — force-release from inside the DOM handler.** It diffed the touch list in
the JS event and force-released lost pointers **once, synchronously** — i.e. *ahead
of* Godot's buffered-input flush for that frame (`use_accumulated_input` is on by
default). Any `InputEventScreenDrag` already queued for the lifted finger was then
flushed on top and **re-added** the pointer, and because that finger sends no further
events, the one-shot watchdog never looked again — so the button stuck indefinitely.
That's exactly why the bug only appeared when a finger **moved slightly** before being
released: a stationary finger queues no drag to resurrect it. Fix: only ever *store*
the snapshot on the push path, and act on it from `_process`, every frame, so it is
self-correcting rather than one-shot.

**Attempt 2 — pull only, and gate `_drag` on the snapshot.** This replaced the push
callback with GDScript reading ad-hoc `window` properties through a *statically typed*
`JavaScriptObject` (the engine's documented pattern uses untyped locals). If that read
path yields nothing on a given browser or export, the poll bails every frame,
`_live_touches` stays `null`, reconciliation never runs — *and* the push-based rescue
is gone too, so even a plain single tap can stick until the next touch clears it.
Hence: keep both paths. The same attempt also made `_drag` discard a drag for a finger
the snapshot said was up, which is unsound in the other direction — during the flush
the snapshot is *newer* than the event stream, so it silently swallows the first drag
of a press-and-slide that lands inside one frame. `_drag` is therefore still deliberately
**not** gated on the fallback path.

**Attempt 3 — per-frame reconciliation of engine-driven state against an id-only
snapshot.** Correct as far as it went (it survives as the fallback), but it left the
engine's touch events as the thing that *creates* pressed state and only ever subtracted
from it. That keeps two dependencies the bug can hide behind: the snapshot must be
reaching GDScript at all, and browser touch identifiers must line up with Godot touch
indices. It also only fires when a touch or pointer event republishes the list, so a
finger lifted while another is held **stationary** stays held until something else moves.
Fix: stop subtracting from engine state and derive the state itself from the browser,
positions included — which takes the id mapping, the release event, and the engine's
event delivery out of the critical path in one move.

## Touch and tilt flow

`benchmark/touch_flow.gd` (`TouchFlow`, scene `benchmark/touch_flow.tscn`) logs what the touch controls do. It plays one recording,
`benchmark/flows/touch.json`, through every scheme in `SCHEMES`: screen touches and drags at fixed fractions of a
1280×720 screen (`TouchFlow.SCREEN`), fed to `_input` as `InputEventScreenTouch` / `InputEventScreenDrag`, and
phone tilts fed to `TiltInput.adopt` in the web bridge's `"x:y:z"` format. Each physics tick it logs
`TickInput.sample()` (every gameplay action's strength and just-pressed bit) as the car reads it, on the tick
after the touch, since Godot only reports a press as just-pressed then. The points are fixed positions, not
region names, so moving or swapping a scheme's rects changes the log.

    godot --headless --fixed-fps 60 res://benchmark/touch_flow.tscn -- [--golden] [--seed=90210] [--out=<file>] [--check=<earlier out file>]

`--check=<file>` compares each tick's row with an earlier output and prints the first that differs. `TouchFlow.play` steps the overlay itself (its `_process` is turned off)
and lays the rects out for `SCREEN`, not the headless window. Tests: `tests/headless/test_touch_flow.gd`.

## Tests

`tests/headless/test_mobile_controls.gd` — visibility gating, the default scheme
(gas / brake / analog slider, recentring, multitouch), steer buttons, the auto-gas
throttle-unless-braking rule, the simple both-sides-brake, the pure `tilt_steer`
maths, the **tilt scheme end-to-end** (a fed reading reaching the analog steer
actions and springing back to centre, no feed meaning no steer, `tilt_invert`
flipping it, the pedals still working under it) plus `TiltInput` itself (no reading
until one arrives, and stale/malformed payloads changing nothing), scheme switching
releasing old inputs, the **NOS button** (present in every
scheme when nitrous is fitted / absent when it isn't, holding the throttle with it while
leaving a separately-held GAS alone, overlapping no other region,
hit-tested ahead of the simple steering halves, appearing and vanishing with the car,
and releasing its action when the car loses nitrous), and the stuck-touch recovery
above. That last group covers both paths: the **positioned pointer snapshot** (a live
pointer presses / drags / releases a region with no engine event involved — the release
case being the actual bug — multitouch partial release, slider capture and recentring,
no mid-drag slider capture, engine touch/mouse events ignored while a snapshot is live,
an unmeasurable page standing the path down, and a stale sequence number discarded), and
the **id-only fallback** (a lost finger clears its button / recentres the slider, held
fingers and the mouse pointer survive, no snapshot means no reconciliation, and — the
older regression — a stale drag that resurrects a lifted finger is reconciled away within
the frame rather than left stuck). Plus the event-path guard that a re-press by a finger
whose release was lost frees the slider. The Settings page + pre-rally gate
were covered in the deleted `test_menu_flow.gd` (the gate was an HQ-title flow); the saved-setting round-trip in
`test_save_manager.gd`.

## Touch events are processed once, not twice

`project.godot` leaves `input_devices/pointing/emulate_mouse_from_touch` at its default
`true`, so Godot synthesises a mouse event for every touch. `mobile_controls.gd::_input`
handles touch *and* mouse, so each finger used to be processed twice — once at
`event.index`, once at index -1.

`_input` now early-returns on `_is_emulated_mouse(event)` for both the
`InputEventMouseButton` and `InputEventMouseMotion` branches. Godot stamps synthesised
events with `device == InputEvent.DEVICE_ID_EMULATION` (-1); a real mouse reports a
non-negative device id. So a finger is handled once, and a desktop tester running with
`mobile_controls_force` still drives the overlay with a real mouse.

> **Do NOT "fix" this by setting `emulate_mouse_from_touch = false` project-wide.** The
> menus and the HQ table-pan *depend* on touch-generated mouse events (see
> [menus.md](menus.md)); flipping the project setting would break them. Filtering inside
> `_input` is the safe, local fix.

## Rust port (`crates/game/src/touch.rs`)

`game::touch::Controls` is `mobile_controls.gd` plus `tilt_input.gd`'s maths: the six schemes' hit layouts (`compute_layout`), per-finger ownership (`press`/`drag`/`release`, one finger captures the steering slider, a re-pressed id drops its stale hold), `Outputs {gas, brake, nitrous, steer}` from `update(gravity)` (auto gas = not braking, NOS also counts as gas), `tilt_steer`, `gravity_from_orientation`, `bottom_band_lift`, and `paint`. Scheme is the profile setting `mobile_control_scheme` (`scheme_from_setting`), saved by `Shell` on `Effect::Scheme` and loaded when the pause menu opens. Tuning comes from the `mobile_*` / `tilt_*` config via `Params::from_config`.

Wiring: `Shell.touch` is configured and painted in `Shell::paint_hud` (hidden and cleared while a menu, photo, talk or map page covers it; it lifts the minimap and dial via `LiveHud.lift`). `app/src/play.rs` `Player::touch` converts window pixels with `shell::window_to_logical` (per-axis scale), gives a finger that lands on a control to `Controls`, otherwise to chase-camera free look; `drive_input` merges `Controls::update` with keyboard/pad. Touch events set `touch.active`; any key or pad press clears it (controls hide). `platform::input::touchscreen()` sets the initial state; `mobile_controls_force` makes a left-mouse drag act as a finger. Web tilt: `platform::input::tilt()` returns (beta, gamma, screen angle), asks `DeviceOrientationEvent.requestPermission` on the first tap (iOS).

Deviations: the simple scheme's two halves are drawn only as faint arrows plus a held tint, not Godot's half-screen black panels; no JS pointer watchdog (winit touch phases, Cancel and stale-press clearing replace it); no tilt-sensitivity setting page yet (config only). Unverified: the wasm tilt/permission code has not been compiled (no wasm target installed) and nothing has run on a real device. Tests: `crates/game/tests/touch.rs`, `window_points_scale_per_axis` in `crates/app/src/shell.rs`.
