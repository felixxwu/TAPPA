# Platform base: physics, renderer, platform layer and the web build

**Source:** `crates/physics`, `crates/render`, `crates/platform`, `crates/assets`, `crates/app`
(`main.rs`, `web.rs`, `checks.rs`, `mobile.rs`), `tools/build_viewer_web.sh`, `web/game/index.html`.

**Tests:** `crates/physics/src/drop_check.rs` (`#[cfg(test)]`), `crates/physics/tests/determinism_option.rs`,
`crates/render/tests/probe.rs`, `crates/render/tests/renderer.rs`; the platform checks below.

The crates every other part of the game stands on:

| Crate | Role |
|---|---|
| `crates/assets` | Reads the neutral `.tapn` files and the level bake into plain CPU data (see [neutral-format.md](neutral-format.md)); `asset_check` bin prints their manifest. No GPU or window dependencies. |
| `crates/physics` | Jolt 5.4.0 (submodule `third_party/JoltPhysics`) through a C++ shim (`cpp/shim.cpp`, built by `build.rs`), with Jolt's cross-platform `deterministic` feature on by default. `drop_check.rs` is the box-drop scene the determinism checks use. |
| `crates/render` | wgpu 25 (`Gpu`), the WGSL shaders, the CPU culling reference `cull_cpu` and the GPU `Probe`. Renderer core: [renderer.md](renderer.md). |
| `crates/platform` | The only crate that knows native from web: the worker pool (`Workers::spawn(..)` → `Job`, `.join().await` / `try_take`), `sleep_ms`, `load` / `load_many`, `now_ms`, plus audio, storage, input, pads, window and HTTP modules. |
| `crates/app` | The `viewer` bin (native) and the wasm lib (web): the playable game (`viewer --play`, the web page with no query), the Hafren replay (`viewer --replay`, `?replay=1`; see [benchmark.md](benchmark.md)) and the platform checks (`--check=<name>`, `?check=<name>`). |

`tools/dep_guard.sh` fails if a headless crate (`assets`, `physics`, the simulation crates, `config`,
`ui`, `game`) pulls in wgpu, winit, cpal or web-sys.

## Platform checks (`--check=<name>`)

`crates/app/src/checks.rs` `run` executes one check and returns `{"ok", "detail"}` JSON, natively
(`viewer --check=<jolt|jolt_worker|gpu>`) and in the browser (`?check=<name>`, through
`web.rs` `run_jolt_trace` / `run_jolt_worker` / `run_gpu_probe`), so the two outputs can be diffed.
`tools/web_check.mjs <check> [--expect=<native.json>]` drives headless Chromium through it. What each
check proves: [determinism.md](determinism.md) → "Physics determinism checks".

The GPU tests in `crates/render/tests` run wherever there is a GPU and skip without one, or fail with
`TAPPA_PARITY_REQUIRED=1` ([testing.md](testing.md)). For the culling tests (`probe.rs`, and the count tests in
`renderer.rs`), `TAPPA_GPU_FALLBACK=1` asks for a software adapter; `TAPPA_GPU_ADAPTER=<name>` (e.g. `llvmpipe`)
makes `probe.rs` require a particular one.

## Web build (`tools/build_viewer_web.sh`)

- A pinned nightly (`NIGHTLY`, default in the script) with `build-std` and atomics; Jolt's C++ is
  compiled by wasi-sdk (`tools/wasi_sdk.sh`) and linked into `wasm32-unknown-unknown` with shared,
  imported memory. `crates/physics/build.rs` defines `JPH_PLATFORM_WASM` by hand.
- `wasm-bindgen` is pinned at 0.2.104 (older versions panic on C++ static constructors). Output goes
  to `build/viewer/`.
- `crates/physics/src/wasm_stubs.rs` stubs the few WASI imports the wasi-sdk libc/libc++ archives use
  and no-ops `atexit` / `__cxa_*`, so the module needs no WASI host.
- Linked with `--entry=_initialize`, so wasm-ld doesn't wrap every export in the constructor/destructor
  calls (that re-ran Jolt's static constructors in every rayon worker and hung `initThreadPool`);
  `web.rs` `start` (`#[wasm_bindgen(start)]`) runs `__wasm_call_ctors` once.
- The script rewrites the rayon worker's `import('../../..')` to `viewer.js` so a plain static server
  works, inlines the Jersey 10 font into `index.html` for the loading screen, and copies
  `benchmark/runs/hafren.rec` next to the page.
- `web/game/index.html` needs COOP/COEP (`crossOriginIsolated`). It starts the rayon pool for the
  `jolt_worker` check and for playing (2–4 threads).

Mobile and desktop packaging (iOS `viewer_play`, Android `android_main`, Windows, Linux) and the CI
jobs that build them: [release-pipeline.md](release-pipeline.md).
