# Racing wheel input and force feedback

**Status:** the controller debug tool exists; wheel input mapping, direct steering and force feedback are planned (`todo/2026-12-10-steering-wheel-ffb.md`, stages 1-3).
**Source:** `crates/platform/src/pads.rs` (debug tool), `crates/platform/src/input.rs` (`Gamepads`, the standard-layout mapping the game uses today), `crates/app/src/main.rs` (`--pads`), `.github/workflows/deploy.yml` (`Pads.bat`)
**Tests:** `crates/platform/src/pads.rs` (formatting and axis-range tracking; no hardware needed)

## Controller debug tool

`viewer --pads` (or `--pads=<seconds>`, which stops after that long) prints every controller `gilrs` can see: name, system name, vendor:product, uuid, how `gilrs` maps it (SDL mapping / driver layout / none), whether `gilrs` can send it force feedback, power. Then it prints raw events live: axes as `pad N axis <code> (<gilrs name>) <value>` with the lowest and highest value seen so far, buttons as pressed / released. Axis jitter below 0.05 is not repeated. At the end (time limit only) it prints each axis's range.

The Windows zip ships `Pads.bat` beside `Tappa.bat`: double-click it with the wheel plugged in, turn the wheel, press each pedal and paddle, and read off which code is which. This is how the raw layout of a wheel is learned before the input mapping is built.

Notes for reading it:
- On Windows `gilrs` uses the Windows.Gaming.Input backend (`gilrs-core` `windows_wgi`). A wheel that is not an Xbox-style pad usually shows `mapping: none (raw codes only)` and axes named `Unknown`; the code is what identifies it.
- `gilrs` force feedback is rumble kinds only (strong/weak magnitude). Constant, spring and damper forces for a wheel need DirectInput on Windows, so "force feedback: not available" for a wheel is expected and is why stage 3 plans a separate backend.
