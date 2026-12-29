# Release pipeline

Everything that happens between a push to `main` and the build being playable.
One workflow, `.github/workflows/deploy.yml`, named **Release**, runs on every push to
`main` (plus `workflow_dispatch`), and it is the only thing that ships: there is no
manual upload step in the normal loop.

A newer push cancels any older run still going (workflow-level `concurrency`, group
`release-<ref>`, `cancel-in-progress`): an older run would only ship an older build, and
Google Play refuses a lower `versionCode` once a newer one is up. Build jobs cache Rust
dependencies (`Swatinem/rust-cache`) and every compiled object, Jolt's C++ included, with
sccache (`mozilla-actions/sccache-action`, `RUSTC_WRAPPER=sccache`, which `cc` picks up
too).

No tests run in this workflow; run them locally (`features/testing.md`).

## Build cache for cloud sessions

`.github/workflows/build-cache.yml` (**Build cache**) runs on a push to `main` that touches Rust code or `config/`, compiles the release
build of the game, the importer and the `game` and `config` tests, and publishes `target/` to the `build-cache`
prerelease. In a cloud session `.claude/hooks/session-start.sh` (on startup) runs `tools/build_cache.sh fetch`, which
unpacks it and marks unchanged sources older than it, so cargo compiles only what changed. It works only because CI builds as a session does: Ubuntu 24.04, as root, the checkout at
`/home/user/TAPPA`, the toolchain in `rust-toolchain.toml`. It is never the "latest" release: players download from that.

## Jobs

| Job | Name in the Actions tab | Ships to |
|-----|-------------------------|----------|
| `export-data` | Import the game's data | The `viewer-data` artifact every build job uses |
| `export-web` | Build & deploy the web game | Cloudflare Pages, https://tappa.felixwu.me (big files in R2) |
| `export-ios-viewer` | Build the iOS game & upload to TestFlight | TestFlight (macOS runner; **switched off with `if: false`** until the App Store setup is done; `continue-on-error`) |
| `export-android` | Build the Android APK and AAB | workflow artifact `rust-android` |
| `publish-play` | Upload the AAB to Google Play (closed testing) | Play closed testing (`alpha`) track |
| `export-windows` | Build the Windows game | workflow artifact `rust-windows` (`viewer.exe`, `Tappa.bat` and its `data/` folder) |
| `export-linux` | Build the Linux game | workflow artifact `rust-linux` (`tappa-linux-x86_64.tar.gz`) |
| `release` | Publish the desktop builds as a GitHub Release | release `v0.<commit count>` with `tappa-linux-x86_64.tar.gz` and `tappa-windows.zip`; players download from https://github.com/felixxwu/TAPPA/releases/latest |
| `publish-itch` | Upload the builds to itch.io | https://felixxwu.itch.io/tappa, channels `html5`, `android`, `windows`, `linux` |
| `deploy-pages` | Deploy /docs to GitHub Pages | GitHub Pages (a redirect to the game + `version.json`, *not* the game) |
| `deploy-rules` | Deploy Firestore rules | Firebase, only when the rules changed |

`export-data` runs the Rust asset importer (`features/asset-importer.md`) into
`build/neutral`, prunes it (`tools/prune_neutral.sh`, see "What the builds ship"), and
fetches the level bakes with `tools/fetch_bakes.sh`, which also downloads
`camera_path.tapn` from the `bakes` release (`assets::camera`, loaded at startup by
`crates/app/src/viewer/load.rs` `load_car_as`; the importer doesn't make it). It uploads both as
`viewer-data`. `export-web`, `export-ios-viewer`, `export-android`, `export-windows` and
`export-linux` all need only `export-data`, so they build in parallel and one failure
doesn't skip the others. `release` waits on the Linux and Windows builds; `deploy-pages`
waits on `export-web` and `release` and is `continue-on-error`. `deploy-rules` has no
`needs`, so a rules failure can't hold up a release; see
[cloud-save.md](cloud-save.md) → *Deploying the rules*.

Each build job runs the same script you'd run locally (`tools/build_viewer_web.sh`,
`tools/build_rust_android.sh`, `tools/build_viewer_ios.sh`, `tools/build_rust_linux.sh`),
so CI and a local build can't diverge. Jobs that stamp a version check out with
`fetch-depth: 0`, because the version string (and the Android `versionCode`) is derived
from the commit count; a shallow clone would report every release as `0.1`.

## The web build on Cloudflare Pages

`export-web` builds the threaded wasm game (`tools/build_viewer_web.sh`), downloads
`viewer-data`, then runs `tools/deploy_pages.sh`, which stages `build/pages` and deploys
it to the Pages project `tappa`, served at **https://tappa.felixwu.me**. The site's own
files live in `cloudflare/`: `_headers`, `_redirects` (old `/rust/` links go to the site
root), `wrangler.toml` (project name and the R2 binding) and `functions/b/[[path]].js`.

- **Layout.** The page is `/index.html`, with its module imports and the `assets` /
  `levels` defaults rewritten to `/b/<build-id>/rust/...`; the script fails if a rewrite
  misses. Under `/b/<build-id>/rust/` go everything in `build/viewer` (`viewer.js`,
  `viewer_bg.wasm`, `loader.js`, ...), `neutral/` (all of `build/neutral`) and `levels/`
  (from `tools/ship_levels.sh`). `hafren.rec` sits beside the page, since the game
  fetches it relative to it. `/sw.js` (generated, lists every `/b/<id>/` file) and `icon_512.png` sit at the root too ([pwa-offline.md](pwa-offline.md)).
- **Cross-origin isolation.** The threaded web build needs `SharedArrayBuffer`, so
  `cloudflare/_headers` sends `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp` on every path. Pages doesn't apply
  `_headers` to Function responses, so the Function sets them itself.
- **Files over 25 MiB go to R2.** Pages rejects bigger files (the level bakes).
  `put()` in `deploy_pages.sh` gzips every such file and uploads it to the R2 bucket
  `tappa-builds` with `wrangler r2 object put --content-encoding gzip`, and the Function on
  `/b/*` streams it from the `BUILDS` binding on the same origin, so COOP/COEP need no CORS
  or CORP. Cloudflare doesn't compress a Function's streamed R2 body, so the Function sends
  the stored bytes as they are (`encodeBody: "manual"`) and the browser unzips them.
  Anything under `/b/` not in R2 falls through to Pages' static files.
- **No stale builds.** The build id is a UTC timestamp plus the short SHA, new on every
  run, so every file under `/b/<build-id>/` can be cached forever. A `404.html` is staged
  so Pages doesn't answer unknown paths with `index.html` (which would then be cached
  forever under `/b/`).
- **The `bakes` release holds the neutral bake.** `tools/publish_bake.sh` uploads each
  level's `<name>-<neutral key>.bake.bin` (key from `cargo run -p bake -- --key <save>`);
  `tools/fetch_bakes.sh` downloads it by that key (`features/level-editor.md`,
  `features/neutral-format.md`).
- **Other pages.** `docs/sign-in.html` (the email-link landing page, served at
  `/sign-in`; see [cloud-save.md](cloud-save.md)) and `docs/privacy-policy.html` are copied
  in. Pages serves `/x.html` as a redirect to `/x`, query kept. GitHub Pages still
  publishes both from `docs/` too, so their old URLs keep working.
- **Benchmark.** Open `/?replay=1&full=1`; the report POST to `/bench` goes nowhere on
  Pages, read `window.__replay` instead ([benchmark.md](benchmark.md)).
- **Try it locally.** `tools/deploy_pages.sh --dry-run` stages `build/pages` and prints
  the upload and deploy commands instead of running them.

## Phone and desktop builds

- **Android:** `export-android` runs `tools/build_rust_android.sh both`: `cargo ndk`
  (arm64-v8a, NDK r28) builds `libapp.so`, and the Gradle project in `android/` (a
  `NativeActivity` manifest plus a small `MainActivity.java` that keeps the newest launch
  intent and runs full screen, sticky immersive, and an https intent filter for the
  sign-in link host) packages it as `tappa.apk` (app ID `io.itch.felixxwu.rally`) and
  `rally.aab` (`tappa.game`). Both are signed with `ANDROID_KEYSTORE_B64` /
  `ANDROID_KEYSTORE_PASSWORD` (alias `rally`; the APK falls back to a throwaway key if the
  secret is missing). `versionCode` is the commit count. 16 KB pages: NDK r28 plus
  `-Wl,-z,max-page-size=16384`, and `tools/check_android_16kb.sh` fails the job if any
  `.so` in the APK/AAB has a LOAD segment aligned under 16384 (or the APK is not
  zip-aligned to 16 KB). The script stages the game data into
  `android/app/src/main/assets/data` with an `index.txt` (version line, then relative
  paths; Android's `AssetManager` cannot list folders), which `crates/app/src/mobile.rs`
  `extract_assets` copies to internal storage once per version, on a thread
  (`play::STARTUP_JOB`), before `android_main` runs `play::run`. `publish-play` then
  uploads `rally.aab` to Play's closed testing (`alpha`) track with `fastlane supply`,
  one upload at a time (job `concurrency` group `play-upload`).
- **iOS:** `ios/project.yml` (xcodegen) plus `ios/Viewer/main.m`, linking `libapp.a` from
  `tools/build_viewer_ios.sh`. See "iOS and TestFlight" below. The data goes in the app's
  Documents folder (file sharing is on).
- **Windows:** `export-windows` (windows-latest) builds `viewer.exe` and stages it with a
  `data/` folder (neutral files, levels, recording) from `viewer-data`, plus `Tappa.bat`
  (runs `viewer.exe --play` from `data/`), `Pads.bat` and `SetupWheel.bat`. Unsigned.
- **Linux:** `export-linux` (ubuntu-22.04, so the binary runs on glibc 2.35 and newer) runs
  `tools/build_rust_linux.sh` and uploads a tarball of the viewer, its data, a `tappa`
  launcher and `install.sh` (copies the game to `~/.local/share/tappa`, adds a menu entry
  and a `tappa` command in `~/.local/bin`). It refuses to run from the installed copy, so run it from the unpacked
  download. x86_64 only, unsigned; needs ALSA and Vulkan or OpenGL drivers at runtime.

### One-off Cloudflare setup (by hand, once)

Run with a logged-in wrangler (`npx wrangler@4 login`) or the same token CI uses:

```sh
npx wrangler@4 r2 bucket create tappa-builds
# Old builds are only needed by tabs left open; drop them after 30 days (R2's free tier is 10 GB).
npx wrangler@4 r2 bucket lifecycle add tappa-builds expire-old-builds b/ --expire-days 30
npx wrangler@4 pages project create tappa --production-branch main --force  # --force: wrangler otherwise tries to make a Workers project and fails
```

Then in the dashboard: Workers & Pages → `tappa` → Custom domains → add
`tappa.felixwu.me` (Cloudflare creates the CNAME if `felixwu.me` is on the same
account; otherwise add `tappa CNAME tappa.pages.dev` at the DNS host). Create an
API token with **Cloudflare Pages: Edit** and **Workers R2 Storage: Edit** and add
it and the account ID as the `CLOUDFLARE_API_TOKEN` / `CLOUDFLARE_ACCOUNT_ID`
repository secrets. Finally add `tappa.felixwu.me` to Firebase Auth's authorised
domains ([cloud-save.md](cloud-save.md) → setup).

## The itch.io upload

`publish-itch` pushes four builds with `butler`. The web one is `build/viewer` plus `neutral/`
and `levels/`, unrewritten (`export-web`, "Stage the web build for itch"). The game is
multithreaded, so the itch page needs **SharedArrayBuffer support** switched on, and the
`html5` upload marked "played in the browser" (both by hand, once).
`.github/actions/install-butler` caches butler because itch's download hosts fail often;
`.github/scripts/butler_push.sh` retries while itch is still processing the previous build.

## Secrets

All under Settings → Secrets and variables → Actions; the workflow header lists
them too.

| Secret | Used by |
|--------|---------|
| `BUTLER_API_KEY` | `publish-itch` |
| `CLOUDFLARE_API_TOKEN` / `CLOUDFLARE_ACCOUNT_ID` | `export-web` (Pages deploy and R2 uploads) |
| `ANDROID_KEYSTORE_B64` / `ANDROID_KEYSTORE_PASSWORD` | `export-android`, `publish-play` |
| `PLAY_SERVICE_ACCOUNT_JSON` | `publish-play` |
| `FIREBASE_SERVICE_ACCOUNT` | `deploy-rules` (a *different* project + far narrower role) |
| `IOS_DIST_CERT_P12_B64` / `IOS_DIST_CERT_PASSWORD` | `export-ios-viewer` (the Apple Distribution certificate + private key, as a base64 `.p12`) |
| `IOS_VIEWER_PROVISIONING_PROFILE_B64` | `export-ios-viewer` (the App Store profile for `game.tappa.viewer`, base64) |
| `APP_STORE_CONNECT_KEY_ID` / `APP_STORE_CONNECT_ISSUER_ID` / `APP_STORE_CONNECT_KEY_P8_B64` | `export-ios-viewer` (an App Store Connect API key, role *App Manager*, for the TestFlight upload) |

Plus one **repository variable** (the *Variables* tab, not *Secrets*): `APPLE_TEAM_ID`,
the 10-character team ID, which `export-ios-viewer` signs with. That job is switched off with
`if: false` in `deploy.yml` for now.

`export-android` falls back to an ephemeral keystore when the secret is absent
(with a warning — the APK signature then changes every build, forcing an
uninstall before update). `publish-play` refuses to, because Play App Signing
verifies every upload against the same upload key.

## `publish-play`'s upload step: fastlane `supply`

`publish-play` uploads `rally.aab` with `fastlane supply` (`--track alpha
--release_status completed`, metadata, image and screenshot uploads skipped), reading
`PLAY_SERVICE_ACCOUNT_JSON` through `SUPPLY_JSON_KEY_DATA`. Not
`r0adkll/upload-google-play`: its Play "Edit" session can expire mid-upload with no retry
(`This edit has expired`), which failed releases whose build had succeeded. Uploads run
one at a time (`concurrency` group `play-upload`) because concurrent uploads expire each
other's edit.

## iOS and TestFlight

`export-ios-viewer` runs on a macOS runner, imports `IOS_DIST_CERT_P12_B64` into a
throwaway keychain and `IOS_VIEWER_PROVISIONING_PROFILE_B64` into
`~/Library/MobileDevice` (its UUID goes to `VIEWER_PROFILE_UUID`), then
`tools/build_viewer_ios.sh ipa` archives `ios/project.yml` (manual signing, "Apple
Distribution", `APPLE_TEAM_ID`) and runs `xcodebuild -exportArchive` (method
`app-store-connect`) to `build/ios-viewer/Viewer.ipa`; `altool` uploads it with the App
Store Connect API key, and the `.ipa` is also kept as a workflow artifact. Version
`0.<commit count>`, build number the commit count, passed on the xcodebuild command line.
The project carries what App Store Connect validates: `ITSAppUsesNonExemptEncryption = NO`
(the game only uses HTTPS), a 1024 px opaque icon in `ios/Viewer/Assets.xcassets`, a
generated launch screen. The job is `continue-on-error` until a first upload has been seen
to succeed, and the bundle needs an App Store Connect app record first. No account details
are committed.

Safe areas (notch, home indicator) are handled once for all UI by `ui::stretch::safe_insets`
(see the device checklist below).

### One-off Apple setup (by hand, once)

1. Join the Apple Developer Program; note the **team ID** (Membership page).
2. Certificates, Identifiers & Profiles: register the App ID **`game.tappa.viewer`** (no extra
   capabilities needed); create an **Apple Distribution** certificate (export it with its
   private key from Keychain Access as a `.p12` with a password); create an **App Store**
   provisioning profile for `game.tappa.viewer` with that certificate.
3. App Store Connect: create the app (bundle ID `game.tappa.viewer`, SKU of your choice), fill in
   the listing, the **privacy policy URL**, the **App Privacy** answers (email address and
   user ID; app functionality; linked to identity; no tracking), and the **age rating**
   questionnaire. Add yourself as an internal TestFlight tester.
4. Users and Access → Integrations → App Store Connect API: create a key with the **App
   Manager** role; download the `.p8` (only offered once) and note the key ID and issuer ID.
5. GitHub → Settings → Secrets and variables → Actions: add the secrets in the table above
   (`base64 -i file | pbcopy` for the `_B64` ones), then the `APPLE_TEAM_ID` variable.
6. In `.github/workflows/deploy.yml`, change `export-ios-viewer`'s `if: false` to
   `if: vars.APPLE_TEAM_ID != ''` to switch the job on.

## Gotchas

- **The first Play upload must be done by hand.** The Play Developer API rejects
  the very first upload for a brand-new app; take `rally.aab` from the `rust-android`
  workflow artifact and upload it in the Play console.
- **`deploy-pages` does not publish the game.** `docs/index.html` is a redirect to
  https://tappa.felixwu.me/; the playable web build is what `export-web` deploys to
  Cloudflare Pages. It also publishes `docs/version.json`, generated in the job (not
  committed: its build number is the commit count of the commit being released), which
  is why that checkout uses `fetch-depth: 0` like the export jobs. See
  [update-check.md](update-check.md).
- **Pages needs its source set to "GitHub Actions"** (Settings → Pages), not the
  legacy `/docs` branch build.

## Device checklist

What CI can't see. Run it by hand on each platform before each release. Platforms: **Web** (desktop Chrome plus iPhone Safari and Android Chrome against the deployed build), **Android** (a release build from Play closed testing), **iOS** (a TestFlight build on a notched iPhone), **Windows** (the release zip on a real machine). Write down the build number, device and result of each row; a row that can't be run on a platform is marked N/A with the reason, not skipped.

How the game does each thing (so a failure points at the right code): audio is `platform::audio` (web: an `AudioContext` that `start_audio` resumes on the first `keydown`, `pointerdown` or `touchend`), lifecycle is `platform::lifecycle` (`FocusLost`, `Hidden`, `Paused` and `Closing` make `app::play` call `persist.flush`; `Resumed` and `Shown` call `persist.cloud.resume`), saves are `platform::storage::Storage` (files in the app data folder natively, `localStorage` on web; each write goes to a temp file and is renamed), safe-area maths is `ui::stretch::safe_insets`, fed by `platform::window::safe_area` (iOS `safeAreaInsets`, Android `content_rect`) into `Shell::set_safe_area`, which lays menus, loading and dialogue out inside the safe rect and shifts the HUD and touch controls by the start inset (`hud_logical` for finger positions), and sign-in is `game::cloud::auth` (link from `sendOobCode`, code finished by `sign_in_with_link`; see [cloud-save.md](cloud-save.md)).

| # | Check | Steps | Passes when | Web | Android | iOS | Windows |
|---|---|---|---|---|---|---|---|
| 1 | Background and resume mid-drive | Start the world, drive at speed. Web: switch tab for 30 s. Phones: go Home (or open another app) for 30 s, then return. Windows: minimise for 30 s. | The game comes back without a restart or black screen; the car is where it was left and not launched or flipped; engine audio returns; touch or key input works at once and no key or throttle stays stuck down; the frame rate recovers within a few seconds. | x | x | x | x |
| 2 | Web audio unlocks on the first tap | Open the page fresh (hard reload, no prior interaction); do not click. Then tap or press a key once. Repeat on iPhone Safari with the silent switch off. | No sound and no console error before the first input; engine and menu sound start within a second of the first tap, key or click, and keep playing after a tab switch and back. | x | | | |
| 3 | Fullscreen on and off | Turn fullscreen on in Settings > Display (or the platform's gesture: F11 on desktop), then off. Rotate a phone while on. | The picture fills the screen when on and returns to a window when off, with no stretch, letterbox bars in the wrong place or stale size after rotating; menus and the HUD stay inside the screen; Esc or the setting turns it off again. Desktop and web have the toggle (Settings > Display > Fullscreen, or F11; `Shell::take_fullscreen_request` / `sync_fullscreen`, applied in `app::play`); on Android and iOS the game is always fullscreen, so the button is hidden there. | x | x | x | x |
| 4 | Safe areas on a notched iPhone | On an iPhone with a notch or Dynamic Island, run in landscape both ways (notch left and right) and in portrait if the build allows it. Open the HUD, pause menu, settings and the touch controls. | No text, button, minimap or touch control sits under the notch, the home indicator or a rounded corner; every menu button is fully tappable; the 3D picture may run edge to edge. Spot-check an Android phone with a camera cut-out the same way. | x | x | x | |
| 5 | Save survives a closed tab or killed app | Play until the profile changes (buy or change something, earn money). Then end the app the hard way: close the tab without leaving the page by menu, swipe the app away from the app switcher, or kill the process (Windows: End task). Reopen. | The change is still there, the profile is not reset, and nothing reports a corrupt save. Repeat once by killing it a second after the change, to catch a missed flush; losing at most the last few seconds of driving is fine, losing a purchase is not. | x | x | x | x |
| 6 | Email sign-in link opened from the device's mail app | Settings > Account > Sign in, enter an address you can read on the same device, send. Open the email in the device's mail app and tap the link. Phones: use a store (Play or TestFlight) build, since only those build the link to open the app (`Config::store_build`). Web: the link opens the game itself. | Phone store build: the tap opens the game (not the browser) and signs in. Web: the page loads, signs in, and the address bar no longer shows `?oobCode=` (so a reload doesn't retry a spent code). Windows, and a phone non-store build: the link opens the sign-in landing page showing a code (row 7). All: the account page shows the address as signed in and a cloud save pulls or pushes. A used or expired link shows a plain error and leaves the player signed out. | x | x | x | x |
| 7 | Typing the email and pasting the code | On the account page, type the email with the on-screen or hardware keyboard, send the link, read the code from the landing page in the mail or browser, copy it, return to the game and paste it, then confirm. Also paste the whole link instead of the bare code. | Typing works with the device keyboard on every platform (letters, `@`, `.`, backspace); the code field accepts a paste (Ctrl or Cmd+V on desktop and web, the keyboard's paste on phones) and a pasted whole link works the same as the bare code (`code_from`); a wrong code shows the "Paste the code from the sign-in page." or an error message and can be retried. Paste: `platform::clipboard::get_text` reads the clipboard natively, via JNI `ClipboardManager` on Android and `UIPasteboard` on iOS; on web it starts an async `readText` (the browser may ask permission) and `Shell::poll_paste` types the result in on a later frame via `clipboard::take_pasted`. On Android `Shell::typed_text` makes `Player::sync_keyboard` show or hide the on-screen keyboard (`platform::soft_keyboard::show`), and printable key presses arrive as `DeviceEvent::Text` (winit's key text) because key codes cannot spell `@`. Android deep link: `platform::storage::take_launch_link` reads (and clears) the launch intent's data over JNI at startup and on every resume, and `persist.open_link` finishes the sign-in; it is unverified on a device, as is whether the host's `assetlinks.json` lets `autoVerify` open the app directly. | x | x | x | x |

Run order that avoids rework: 1 and 5 first (they exercise the same flush path), then 2 to 4 (presentation), then 6 and 7 (they need a signed-out profile and a fresh email each time; reuse of a used link is itself a test).

## What the builds ship

`tools/neutral_unshipped.txt` lists the importer outputs in `build/neutral` the Rust game never loads (the car `.glb` models, since the car comes from `car.tscn.tapn`, duplicate car textures, other biomes' skies, trees and ground, the small Welsh tree sheets the 512 px ones replaced, unused app icons, and `index.json`). `tools/prune_neutral.sh <dir>` deletes them, then runs `pack_textures` so every shipped texture is lossy WebP q90 (shipped textures 17.4 MB -> 2.8 MB; see `features/asset-importer.md`). CI runs it on `build/neutral` right after the asset check in `export-data`, so every build takes the pruned artifact; `build_rust_android.sh`, `build_viewer_ios.sh` and `build_rust_linux.sh` also prune their staged copy so local builds match. Proof of the list: every game file read goes through `platform::load`, and a play session's loads (cars, skies, trees from the bake's `tree_kinds`, icons, npc art, music) were logged; the remaining set equals the loaded set. A path built from ids the list hides shows up as a missing-file error in a native `viewer --play` run, so add new loads to the game, not the list. `camera_path.tapn` is loaded by `viewer::load_car_as`, and `hafren.rec` by `game_loop::load_game` (car, spawn, seed).

**Level files shipped:** `tools/ship_levels.sh <dir>` stages each level's bake, buildings and a copy of the save without `heightWebp` and `treesBin` (the bake replaces them), stamped with `neutralKey`, the full save's neutral key (from `bake --key`), so the home screen's stale-bake check matches the bake; every build and `tools/deploy_pages.sh` use it. The game builds its ground index lists and grass tufts in code (`viewer/layout.rs` `assemble`, `tuft_meshes`).
