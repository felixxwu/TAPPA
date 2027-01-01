# Code notes: `crates/platform`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/platform/src/audio.rs`

- `AudioHandle`: The main thread's end of the audio thread: commands go in a ring, the engine frames and layers replace the slot's value.
- `muffle`: The cutoff in Hz for the sounds outside the car; 0 turns it off.
- `send`: A full ring drops the command rather than wait; the ring holds far more than a frame produces.
- `open`: A worker thread runs the mixer into a ring in the shared wasm memory, and an AudioWorklet plays the ring; needs the page's `initThreadPool`.
- `dropouts`: Web only: how many times the worklet ran out of rendered sound and for how long, since the page loaded. It counts only once the ring has first filled to `AHEAD`; a suspended `AudioContext` does not run the worklet, so it cannot count then. `window.__audioStats()` gives the same numbers to scripts, with whether a stage is being driven (`report_driving`) and the frames drawn (`report_drawn_frame`). It does not see the browser's audio thread itself running late.
- `AHEAD`: How far the mixer renders ahead of the speaker: the delay on every sound, and the slack before a busy worker crackles.
- `open`: Keeps draining commands while the browser holds the sound back (no click yet), so the ring never fills up. `Mixer::wait` drops one-off sounds held back too long, or they would all play together at the first click.

## `crates/platform/src/audio_device.rs`

- `AudioOut::follow_default_device`: Called every frame. cpal on Windows and AAudio end a stream for good when its device goes away, so any stream error drops the stream and opens the default device again, at most once a second (`RETRY_MS`), so a device that opens but fails at once doesn't stall every frame. On macOS cpal's default output follows the system by itself.
- `AudioOut::mixer`: Outlives the streams, so music, volumes and engine voices carry over. Only one stream exists at a time, so the callback's `try_lock` never has to wait for another one.
- `play_unheard`: With no device, the main thread renders and throws away the time that passed: the command ring keeps emptying, music stays in time and old beeps don't pile up for the next device.
- `Feed`: Fits the mixer's fixed rate to a new device's rate by linear interpolation. Music and engine voices are made for the first device's rate, so the mixer keeps it.
- `Device` (Android): AAudio plays a float stereo stream at 48 kHz (the system resamples if the device runs at another rate).

## `crates/platform/src/clipboard.rs`

- `set_text`: Web reads are async and permission-gated: `get_text` starts one and `take_pasted` returns its result on a later frame.
- `get_text`: Always `None` on web; call it from a key press and collect the text with `take_pasted`.
- `take_pasted`: Text a web `get_text` read has delivered since the last call; always `None` off the web.
- `android`: Runs `f` with the JNI env, the activity and its `ClipboardManager`; a Java exception becomes `None`.

## `crates/platform/src/dualshock.rs`

- `FULL_REPORT`: The first byte of the Bluetooth report with everything in it; byte positions in `BUTTONS` and `Controls::read` count from that byte.
- `STICK_REST`: Worn sticks don't rest at exactly the middle; `gilrs` hides that for every other pad.
- `Reader::poll`: Runs the calling thread's run loop only in the reader's own mode, so reports arrive during this call and at no other time. Reports queue up between calls, so a quick tap is not lost.
- `Reader::poll`: The nth DualShock heard from is taken to be the nth one `gilrs` lists, as `gilrs` doesn't say which device is which. Simple reports are counted too, to keep that order. Two connected at once was not tried.

## `crates/platform/src/http.rs`

- `Pending`: Transport failures (no connection, bad URL) are `Err`; any HTTP status, even 4xx/5xx, is `Ok`.
- `Pending::try_take`: `None` means the reply is still coming; a worker that ends without replying (a panic) is an `Err`, so callers polling it don't wait forever.
- `TIMEOUT_MS`: After this long without a reply the request is an `Err`. The multiplayer signaller sends and polls one request at a time, so one that hung would leave a host deaf to new joiners. `Pending` keeps the time itself because the browser's `fetch` has no limit and `ureq`'s leaves out the DNS lookup; `ureq` gets the limit too so its thread ends.

## `crates/platform/src/input.rs`

- `DeviceEvent`: `code` is the physical key position named like the DOM `KeyboardEvent.code` ("KeyW", "ArrowUp", "Space").
- `key_code`: winit's names are the DOM's except for the Cmd/Windows keys, which it calls `SuperLeft`/`SuperRight`.
- `DeviceEvent::Text`: The printable text a key press produced in the player's own keyboard layout, which `Key` codes (physical positions) cannot spell.
- `typed_text`: Sent just before the press's `Key`, so the key that starts editing a field does not also type into it.
- `(top level)`: Scroll in mouse-wheel notches; a touchpad sends fractions of one.
- `(top level)`: Every axis reading with the code `gilrs` gives it, mapped or not: a racing wheel's axes arrive here.
- `WHEEL_NOTCH_PX`: Pixels of touchpad scroll that count as one notch of a mouse wheel.
- `translate_window_event`: Window input events become `DeviceEvent`s; everything else (resize, focus, close) is not input.
- `Gamepads`: Gamepads, polled at every event-loop pass (`new_events`) as well as at redraw, so a button press does not wait for the next rendered frame. Missing backends (iOS, Android) leave it empty rather than failing.
- `PadReleases`: `gilrs` reports a disconnect without releasing what the pad held, so the matching releases are sent first, ahead of `PadConnected { connected: false }`. Raw axes are left out: 0 is half a pedal on a wheel, so `Wheel::unplugged` drops those readings instead.
- `tilt`: Device tilt as (beta, gamma, screen angle) in degrees, from the browser's `deviceorientation` (installed on first call, and the iOS permission asked on the next tap). Native builds have no sensor wired yet.
- `touchscreen`: Whether the device has a touchscreen: phones and tablets always, a browser when it reports touch points.

## `crates/platform/src/lib.rs`

- `join`: Polls instead of blocking: the web main thread may not wait on a worker. A worker that panicked never sends, so `join` panics rather than polling forever.
- `load`: On web a download that drops, or that a busy or failing server turns away (408, 429, 5xx), is asked for again after each of `RETRY_WAITS_MS`, so one lost request doesn't leave a car or a sound out of the game. Any other status, such as 404, fails at once, because some files are optional. Native builds read the disk, where asking again wouldn't help. On web, a path asked for while it is already downloading waits for that download and gets the same result (`once_at_a_time`): the car previews, the player's car and the pace ghost all read `car.tscn.tapn`, and `web_check.mjs` fails on two downloads of one file at once.
- `load_many`: Loads every path at once (on web all fetches are in flight together, started in list order) and returns the results in the same order.
- `share_loads`: Until the returned `SharedLoads` is dropped, `load_many` keeps every file it reads in memory (tens of MB), so each further split-screen seat loads without reading them again. `Player::seat_files` holds it from the first extra seat until the player no longer hosts a lobby.
- `warn`: Reports a problem the game carries on from: stderr natively, `console.warn` on web, where stderr goes nowhere. Code that runs in the web game uses this, never `eprintln!`, and never passes it tokens, emails or save contents.
- `signal_ready`: Tells the web page the game has drawn its first frame, so it can drop its loading screen (calls `window.__gameReady`); does nothing natively or when the page has no such hook.
- `set_graphics_lost`: The page noticed the browser took the WebGPU device or WebGL context away; `graphics_lost` stays true until a reload. The page watches for it because wgpu 25's web backend drops its device-lost callback before it can fire, and reports nothing for WebGL.
- `show_graphics_lost`: Hands the page the message for its error screen (`window.__graphicsLost`); does nothing natively.
- `next_frame`: Resolves on the next screen refresh on web; natively frames aren't paced, so it returns at once.
- `unix_s`: Wall-clock seconds since 1970, for things that carry on while the game is closed.
- `iso_now`: UTC wall time as `YYYY-MM-DDTHH:MM:SS`, the time stamp on perf reports.

## `crates/platform/src/lifecycle.rs`

- `should_flush`: True when the app may be killed next, so unsaved state must be written now.

## `crates/platform/src/memory.rs`

- `used_bytes`: The footprint Activity Monitor shows and iOS limits apps by.

## `crates/platform/src/pads.rs`

- `(module)`: A console look at what the operating system says each controller is: its name, ids, whether `gilrs` can send it force feedback, and every raw axis and button it reports, with the lowest and highest value each axis has shown. Written for racing wheels, whose layout the game does not know yet: run `viewer --pads`, turn the wheel and press the pedals, and the output says which code is which.
- `mapping`: How `gilrs` maps the device: "sdl mapping", "driver layout" or "none (raw codes only)".
- `AxisRanges`: Lowest and highest value each (pad, axis code) has shown, so the real travel of a wheel or pedal can be read off.
- `note`: Records `value`; returns the new `(min, max)` when this widened the range (or was the first reading).
- `monitor`: Prints the connected controllers, then every raw event until `seconds` pass (or forever with `None`; stop with Ctrl+C).
- `monitor`: A steady axis that only jitters is not worth a line each time.

## `crates/platform/src/pictures.rs`

- `save`: Returns where the picture went, for the player to read.
- `KEEP_FOR_DOWNLOAD_MS`: The browser reads the picture after the click returns, so its URL has to outlive the call.

## `crates/platform/src/storage.rs`

- `set`: Writes a temp file then renames it, so a crash never leaves a half-written key. A file already there that cannot be read as text is moved to `<key>.unreadable.bak` first, so a damaged save is never lost for good.
- `save_dir`: The save folder sits where Godot's `user://` folder for this game was, so saves from before the Rust port still load. Mobile builds pass their own app folder instead.
- `take_page_query`: The page URL's query string (`?oobCode=...` after an emailed sign-in link opened the web game), removed from the address bar once read. Empty off the web.
- `take_launch_link`: The sign-in link that opened the Android app (the launch intent's data), cleared once read so it is handled once; `None` elsewhere or when the app was not opened by a link.

## `crates/platform/src/window.rs`

- `frame`: Called once per display frame; return false to quit.
- `runs_hidden`: Whether frames should go on while a web tab is hidden, where the browser stops drawing (a multiplayer host must keep relaying).
- `ANDROID_APP`: Android's event loop needs the `AndroidApp` that `android_main` receives; it is stored here before `run`.
- `active`: False between the OS taking the surface away (`suspended`) and handing it back; no frames are drawn meanwhile.
- `resumed`: On web the page's `<canvas id="view">` is the window and its CSS sets the size.
- `exiting`: Reloading or closing a browser tab sends no window event, only this, so it is the last chance to save there. Natively `CloseRequested` or `Destroyed` always comes first.
- `run`: Blocks until the window closes (natively); on web it hands control to the browser and returns at once.
- `run`: Frames are driven by each redraw requesting the next; on web, Poll would also spin the main thread between frames.
- `hidden_ticker`: A hidden tab gets no animation frames and its timers slow to once a second, but a worker's timer keeps going: its messages wake the loop for a frame whenever the page is hidden.
- `can_lock_landscape`: Web phones only; the coarse-pointer check keeps it off desktop browsers, which expose `orientation.lock` but reject it.
- `lock_landscape`: Must run soon after a tap: the fullscreen request needs user activation.
- `can_fullscreen`: Whether the platform can put the game full-screen: false on iOS/Android native and on web when the browser exposes no Fullscreen API (iPhone Safari); `Shell::sync_fullscreen` gates the fullscreen button on it.
- `safe_area`: The part of the window (x, y, w, h in pixels) that notches, rounded corners and system bars leave usable; all zeros means no limit is known.
- `only_the_text_box_took_focus`: The canvas loses focus to the web keyboard's text box while a field is edited; that is not the player leaving the game.

## `crates/platform/src/soft_keyboard.rs`

- `Agreed`: The text the browser and the game last shared, so the game only rewrites the browser's box when the text changed some other way (a paste); rewriting on every key would move the caret and break the phone's word suggestions.
- `keep_text`: Passes on a change the game made to the text itself.
- `soft_keyboard.js`: winit focuses the canvas on every touch, so the box takes the focus back on `touchend` and `click` while a field is edited. That is also how a tap brings back a keyboard the player dismissed. The 16 px font stops iPhone Safari zooming in.

## `crates/platform/src/worker_load.rs`

- `MAX`: The most workers the web page starts (`web/game/index.html`).
- `Load::count_to`: A job still running is counted up to now, so one that lasts many frames shows as busy in each of them instead of as idle and then one impossible spike.
- `timed`: Call it only on a worker: it waits for the lock, which a browser's main thread may not do.
- `take`: Milliseconds each worker has worked since the last call, and how many workers there are. It never waits: a worker whose lock is held reads 0 and its time shows in the next frame.
- `clock_ms`: `now_ms` asks the window, which a web worker doesn't have. Each worker's `performance.now` starts at its own creation, so `timeOrigin` is added to share one clock with the main thread.
