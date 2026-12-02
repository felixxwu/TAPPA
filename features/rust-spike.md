# Rust crates and the Phase 3 build spike

The Rust side of the native migration (`todo/2026-11-27-rust-native-migration.md`, plan in `todo/2026-11-28-phase-3-plan.md`): small crates plus CI jobs that prove each risky assumption before more is built on it.

| Crate | Role |
|---|---|
| `crates/assets` | Reads the neutral `.tapn` files (see [neutral-format.md](neutral-format.md)); `asset_check` bin. No GPU/window deps. |
| `crates/physics` | Jolt 5.4.0 (submodule `third_party/JoltPhysics`) through a C++ shim built by `build.rs`; cross-platform-deterministic; `spike.rs` is the R1 box-drop scene. |
| `crates/render` | wgpu 25 `Gpu`, WGSL shaders, `cull_cpu` reference and the GPU `Probe` (R5/R6). Renderer core: [renderer.md](renderer.md). |
| `crates/platform` | The only native-vs-web fork: `Workers::spawn(..).join().await`, `sleep_ms`, `load`. |
| `crates/app` | `viewer` bin (native) and wasm lib; `viewer --check=<jolt\|jolt_worker\|gpu>` runs one check; `viewer --replay` / `--shot=<ticks>` flies the Hafren camera path (`viewer.rs`, see [renderer.md](renderer.md), [benchmark.md](benchmark.md)); web: `?replay=1` (`web.rs` -> `run_replay`). |

`tools/dep_guard.sh` forbids wgpu/winit/cpal/web-sys in the `assets` and `physics` trees.

## Web build (`tools/build_viewer_web.sh`)
- Pinned nightly with build-std + atomics; Jolt's C++ is compiled by wasi-sdk 25 (`tools/wasi_sdk.sh`) for `wasm32-wasip1-threads` and linked into `wasm32-unknown-unknown` with shared, imported memory. `JPH_PLATFORM_WASM` is defined by hand.
- `wasm-bindgen` 0.2.104 (older versions panic on C++ static constructors). Output goes to `build/viewer/`.
- `crates/physics/src/wasm_stubs.rs` stubs the five WASI imports and no-ops `atexit`/`__cxa_*`, otherwise wasm-ld's dtors wrapper traps during init.
- Linked with `--entry=_initialize`, so wasm-ld doesn't wrap every export in `__wasm_call_ctors`/dtors (that re-ran Jolt's static constructors in every rayon worker and hung `initThreadPool` intermittently); `crates/app/src/web.rs` runs the constructors once from a `#[wasm_bindgen(start)]`.
- The script rewrites the rayon worker's `import('../../..')` to `viewer.js` so a plain static server works.
- `web/game/index.html` needs COOP/COEP (`crossOriginIsolated`); it starts the rayon pool only for `?check=jolt_worker`.

## CI risk jobs (formerly `.github/workflows/test.yml`, deleted; see `git log -- .github/workflows/test.yml`)
| Job | Proves |
|---|---|
| Rust native | R1 (Jolt drop trace identical across runs), R1b, R6 on lavapipe |
| Rust web | R2 shared memory + no stray WASI imports, R3 wasm trace == native, R4 shape built on a worker, R5 WebGPU probe on SwiftShader. Runs on ubuntu-24.04 (Playwright 1.52 has no 26.04). `tools/web_check.mjs` drives headless Chromium with a 4 min hard timeout. |
| Rust Windows | R6 on WARP |
| Rust Apple / Android | R7 builds (iOS needs `IPHONEOS_DEPLOYMENT_TARGET=16.0`). The iOS app ("TAPPA Rust", landscape) plays the game full-screen: `ios/Viewer/main.m` calls `mobile.rs` `viewer_play(<bundle>/data)`, which runs `play::run` (winit owns `UIApplicationMain`; iOS 27 kills apps without the scene lifecycle, so `Info.plist` declares `ViewerSceneDelegate` from `main.m`, which moves winit's windows into the scene; the iOS simulator can't run the renderer (no indirect draws), so it only checks startup; touch: hold = throttle, left/right 40% steers, two fingers brake, pause button via `Shell`; audio is the silent stub; menus and HUD keep inside the notch via `Shell::set_safe_area`, fed by `platform::window::safe_area`, unverified on a device). `tools/build_viewer_ios.sh` stages `build/neutral`, the Hafren bake files, `hafren.rec` and `car_setup*` into `ios/data/`, which `ios/project.yml` bundles as a folder reference (needs `build/neutral` and `tools/levels/*.bake.bin` present, so the CI job needs them fetched). Android also plays the game: `android_main` extracts (on a thread) the bundled `assets/data` (listed by `data/index.txt`, staged by `tools/build_rust_android.sh`) into `internal_data_path` on first launch or version change, sets `HOME` there, hands winit the `AndroidApp` (`platform::window::set_android_app`) and runs `play::run`; touch is the iOS input; audio is AAudio via the `ndk` crate (`platform::audio`); the old offscreen replay still runs when `<external_data_path>/replay` exists. Not yet run on a device. The deploy workflow's `export-ios-viewer` also signs the iOS viewer and uploads it to TestFlight (`tools/build_viewer_ios.sh ipa`, secret `IOS_VIEWER_PROVISIONING_PROFILE_B64`; see release-pipeline.md) |

Probe tests are gated by env: `TAPPA_GPU=1`, `TAPPA_GPU_FALLBACK=1`, `TAPPA_GPU_ADAPTER=llvmpipe`.
