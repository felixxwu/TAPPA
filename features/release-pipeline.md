# Release pipeline

Everything that happens between a push to `main` and the build being playable.
One workflow — `.github/workflows/deploy.yml`, named **Release** — runs on every
push to `main` (plus `workflow_dispatch`), and it is the only thing that ships:
there is no manual upload step in the normal loop.

**Tests:** `tests/headless/test_update_check.gd`, `tests/headless/test_export_presets.gd`

## Jobs

| Job | Name in the Actions tab | Ships to |
|-----|-------------------------|----------|
| `publish-play` | Upload the AAB to Google Play (internal) | Play internal track |
| `export-data` | Import the game's data | The `viewer-data` artifact every build job uses |
| `export-web` | Build & deploy the web game | Cloudflare Pages, https://tappa.felixwu.me (big files in R2) |
| `export-ios-viewer` | Build the iOS game & upload to TestFlight | TestFlight (macOS runner; **skipped until the `APPLE_TEAM_ID` variable is set**) |
| `export-android` | Build the Android APK and AAB | workflow artifact `rust-android` only (no store upload yet) |
| `export-windows` | Build the Windows game | workflow artifact `rust-windows` (`viewer.exe` plus its `data/` folder) |
| `export-linux` | Build the Linux game | workflow artifact `rust-linux` (`tappa-linux-x86_64.tar.gz`) |
| `deploy-pages` | Deploy /docs to GitHub Pages | GitHub Pages (a redirect to the game + `version.json`, *not* the game) |
| `deploy-rules` | Deploy Firestore rules | Firebase, only when the rules changed |

**Only the Rust game ships (since 2026-12-01).** The Godot jobs (`compile-check`, the
Godot web export, `export-android`, `export-windows`, `publish-play`, `export-ios`) were
removed from `deploy.yml`; the Godot project and its build scripts are still in the repo,
and the sections below that describe them are history until Godot is deleted. No release job installs Godot:
`export-data` runs the Rust asset importer (`features/asset-importer.md`) into `build/neutral`, fetches
the level bake, and `tools/fetch_bakes.sh` also downloads `camera_path.tapn` from the `bakes` release (recorded once from
Godot with `tools/neutral_export.tscn -- --camera=/--geometry=`; the game loads it at startup in `viewer.rs` `load_car_as`, and the importer doesn't make it), and uploads both as `viewer-data`. `export-web`, `export-ios-viewer`, `export-android` and
`export-windows` all need only `export-data`, so they build in parallel and a web failure doesn't skip them; `deploy-pages` waits on
`export-web` and is `continue-on-error`. `deploy-rules` has no `needs`, so a rules
failure can't hold up a release — see [cloud-save.md](cloud-save.md) → *Deploying the
rules*.

The gate loads every script and scene with the autoloads present (`tools/compile_check.tscn`), so a parse error fails the release before anything is exported.

Each export job builds through the same `build_*.sh` script you'd run locally
(`build_web.sh`, `build_android.sh`, `build_windows.sh`, `build_android_play.sh`),
so CI and a local build can't diverge. All of them check out with
`fetch-depth: 0`, because the version string (and the Android `versionCode`) is
derived from the commit count — a shallow clone would report every release as
`0.1`.

Godot is pinned to `env.GODOT_VERSION` (4.6.3) to match the local editor and to
keep the Android build template on target API 36.

## The web build on Cloudflare Pages

`export-web` runs `./build_web.sh`, then `tools/deploy_pages.sh`, which stages
`build/pages` and deploys it to the Pages project `tappa`, served at
**https://tappa.felixwu.me**. The site's own files live in `cloudflare/`:
`_headers`, `wrangler.toml` (project name and the R2 binding) and
`functions/b/[[path]].js`.

- **Cross-origin isolation.** The threaded web build needs `SharedArrayBuffer`, so
  `cloudflare/_headers` sends `Cross-Origin-Opener-Policy: same-origin` and
  `Cross-Origin-Embedder-Policy: require-corp` on every path. Pages doesn't apply
  `_headers` to Function responses, so the Function sets them itself.
- **Files over 25 MiB go to R2.** Pages rejects bigger files, and `index.wasm` and
  `index.pck` (which holds the level bake) are bigger. `deploy_pages.sh` uploads
  every engine file over 25 MiB to the R2 bucket `tappa-builds` with
  `wrangler r2 object put`, and the Function on `/b/*` streams them from the
  `BUILDS` binding on the same origin, so COOP/COEP need no CORS or CORP. Anything
  under `/b/` not in R2 falls through to Pages' static files.
- **The R2 files are stored gzipped** (`--content-encoding gzip`; the wasm 37 MB →
  9 MB). Cloudflare doesn't compress a Function's streamed R2 body or
  `application/octet-stream`, so the Function sends the stored bytes as they are
  (`encodeBody: "manual"`) and the browser unzips them. Godot's progress bar uses the
  uncompressed sizes in `GODOT_CONFIG.fileSizes`, which still match.
- **No stale builds.** Every engine file (`index.js`, the audio worklets, the wasm,
  the pck) sits under `/b/<build-id>/` (a UTC timestamp plus the short SHA, new on
  every run) with `Cache-Control: public, max-age=31536000, immutable`.
  `deploy_pages.sh` rewrites `index.html` to load from there (`executable` and
  `fileSizes` in `GODOT_CONFIG`, and the `index.js` script tag) and fails loudly if
  Godot's shell no longer matches. `index.html` and the sign-in page are
  `Cache-Control: no-cache`. R2 uploads go first, so a live `index.html` never
  names a missing file. A `404.html` is staged so Pages doesn't answer unknown
  paths with `index.html` (which would then be cached forever under `/b/`).
- **The `bakes` release holds the neutral bake.** `tools/publish_bake.sh` uploads each level's Godot-free `<name>-<neutral key>.bake.bin` (key from `cargo run -p bake -- --key <save>`); `tools/fetch_bakes.sh` downloads it by that key, with no Godot (`features/level-editor.md`, `features/neutral-format.md`).
- **Other pages.** `docs/sign-in.html` (the email-link landing page, served at
  `/sign-in`; see [cloud-save.md](cloud-save.md)) and `docs/privacy-policy.html`
  are copied in. Pages serves `/x.html` as a redirect to `/x`, query kept.
  GitHub Pages still publishes both from `docs/` too, so their old URLs keep working.
- **Try it locally.** `tools/deploy_pages.sh --dry-run` stages `build/pages` and
  prints the upload and deploy commands instead of running them. To serve it, from
  `cloudflare/`: `npx wrangler@4 r2 object put tappa-builds/b/<id>/index.wasm --file
  ../build/pages-r2/index.wasm --content-encoding gzip --local` (and the pck), then
  `npx wrangler@4 pages dev`.

### The Rust game at the site root

`export-web` builds the threaded wasm game (`tools/build_viewer_web.sh`) and
downloads the data from `export-data`;
`deploy_pages.sh` refuses to deploy without them. It stages the page at
`/index.html` (`cloudflare/_redirects` sends old `/rust/` links there) (its module import and the `assets`/`levels` defaults rewritten to
`/b/<id>/rust/...`) and everything else under `/b/<id>/rust/`: `viewer.js` (plus `hafren.rec`, `car_setup.json` and `car_setups/` beside the page itself, since the game fetches them relative to it; the car data is the committed snapshot `web/game/data`, because the Godot export that makes `build/parity` no longer runs in CI),
`viewer_bg.wasm`, `neutral/` (all of build/neutral but the manifest: car, models, fonts, icons, music, camera path, level geometry, textures, tree
sheets) and `levels/` (bake, buildings, level json). `put()` in the script sends any file over
25 MiB (`*.bake.bin`) to R2 gzipped, like the engine files.
Open `/?replay=1&full=1`; the report POST to `/bench` goes nowhere on Pages,
read `window.__replay` instead.

Phone and desktop builds of the viewer (`crates/app/src/mobile.rs`: it replays offscreen
from a data folder and writes `report.json` there):

- Android: `export-android` runs `tools/build_rust_android.sh`: `cargo ndk` (arm64-v8a, API 28, NDK r28) builds `libapp.so`, and the Gradle project in `android/` (a `NativeActivity` manifest plus a 10-line `MainActivity.java` that keeps the newest launch intent, and an https intent filter for the sign-in link host) packages it as `tappa.apk` (app ID `io.itch.felixxwu.rally`, the old itch APK) and `rally.aab` (`tappa.game`, the old Play bundle). Both are signed with `ANDROID_KEYSTORE_B64` / `ANDROID_KEYSTORE_PASSWORD` (alias `rally`, as the Godot jobs did; the APK falls back to a throwaway key if the secret is missing). `versionCode` is the commit count, which is above Godot's last release because the same count fed it. 16 KB pages: NDK r28 plus `-Wl,-z,max-page-size=16384`, and `tools/check_android_16kb.sh` fails the job if any `.so` in the APK/AAB has a LOAD segment aligned under 16384 (or the APK is not zip-aligned to 16 KB). The script also stages the game data into `android/app/src/main/assets/data` with an `index.txt` (version line, then relative paths; Android's `AssetManager` cannot list folders), which `mobile.rs` `extract_assets` copies to the app's internal storage once per version on a thread (`play::STARTUP_JOB`; `Player::frame` starts loading only once it ends, so the window and input stay serviced meanwhile and the screen is black until then), and `android_main` runs `play::run` (winit `android-native-activity`, AAudio sound). `publish-play` then uploads `rally.aab` to Google Play's internal track (`fastlane supply`, package `tappa.game`, one upload at a time). Nothing uploads the APK to itch.
- iOS: `ios/project.yml` (xcodegen) plus `ios/Viewer/main.m`, linking `libapp.a` from
  `tools/build_viewer_ios.sh`. `rust-apple` builds it for the simulator unsigned;
  `export-ios-viewer` (gated on `vars.APPLE_TEAM_ID`) signs, archives and exports the device `.ipa` (`build_viewer_ios.sh ipa`) and uploads it to TestFlight; see "The Rust viewer on TestFlight" below.
  The data goes in the app's Documents folder (file sharing is on).
- Windows: `export-windows` (windows-latest) builds `viewer.exe` and uploads `rust-windows`: the exe plus a `data/` folder (neutral files, level, recording, car setups) staged from the `viewer-data` artifact; run it with `viewer.exe --play --assets=data/neutral --levels=data/levels`. Unsigned.
- Linux: `export-linux` (ubuntu-22.04, so the binary runs on glibc 2.35 and newer) runs `tools/build_rust_linux.sh` and uploads `rust-linux`: a tarball of the viewer, its data, a `tappa` launcher and `install.sh` (copies the game to `~/.local/share/tappa`, adds a menu entry and a `tappa` command in `~/.local/bin`). x86_64 only, unsigned; needs ALSA and Vulkan or OpenGL drivers at runtime.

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

## `install-butler` — why it's a composite action

Two jobs push to itch, and both need `butler`. That install lives in
`.github/actions/install-butler/action.yml` rather than being copy-pasted per
job, so there's one place to fix when itch's CDN misbehaves — which it does.

itch publishes butler **only** through "broth", over two hostnames
(`broth.itch.ovh`, `broth.itch.zone`) that share a backend and therefore fail
together. Both of these were real, and both threw away fully-built signed
releases over a ~6 MB download:

- run **#438** — all three butler jobs died: `.ovh` failed DNS resolution,
  `.zone` answered `500` to every retry.
- run **#444** — `export-windows` died the same way, `.zone` answering `502`.

The action is built around that failure mode:

1. **Cache first.** `actions/cache/restore` is tried before any network call, so
   the normal path doesn't touch broth at all. butler is a stable upload client,
   so last week's copy pushes today's build fine.
2. **Weekly refresh with a fallback.** The key is `butler-linux-amd64-<ISO year>-<ISO week>`
   with `restore-keys: butler-linux-amd64-`. A new week misses the exact key and
   re-downloads; if that download fails, the newest older entry is already
   restored and gets used with a `::warning::` instead of failing the release.
3. **Alternate hosts across attempts.** Six attempts with backoff
   (`0 5 10 20 40 60` seconds), switching host each time, so each host gets
   three tries spread over ~135s. The old inline step burned six near-instant
   retries on `.ovh`'s DNS failures and then six retries 3s apart on `.zone` —
   roughly 15 seconds of real coverage.
4. **Stage before swapping.** The archive is unpacked into a scratch dir and only
   moved into place once `butler` is confirmed present, so a truncated or
   HTML-error-page "zip" can't clobber a good cached copy. A bad archive counts
   as a failed attempt and moves to the other host.
5. **Only cache what works.** `actions/cache/save` runs after `butler -V` has
   passed and only for a fresh download, so a broken binary is never cached and a
   restored copy isn't pointlessly re-saved. A key collision when both jobs
   download at once is a warning, not a failure.

It only fails hard when broth is unreachable *and* nothing was ever cached.

There is deliberately **no third mirror**: broth is the only source itch
publishes, so any other URL would put an unverified third party in the release
path.

butler ends up on `PATH` (via `$GITHUB_PATH`), so the push steps can call
`butler` by name.

## `butler_push.sh` — retry while itch is still processing

The itch push steps go through `.github/scripts/butler_push.sh` rather than
calling `butler push` directly. itch keeps processing a channel's build for a
while after butler returns, so when pushes to `main` land a few minutes apart
the next run can reach the same channel first and get a 400 "channel X's latest
build is still processing, try again later" (runs #743, #744, #747 and #749 on
2026-10-23, all on the Windows `.exe`). The script retries on that error only,
up to 10 times 30 s apart; any other butler failure still fails the job at once.

## Secrets

All under Settings → Secrets and variables → Actions; the workflow header lists
them too.

| Secret | Used by |
|--------|---------|
| `BUTLER_API_KEY` | the two itch push steps |
| `CLOUDFLARE_API_TOKEN` / `CLOUDFLARE_ACCOUNT_ID` | `export-web` (Pages deploy and R2 uploads) |
| `ANDROID_KEYSTORE_B64` / `ANDROID_KEYSTORE_PASSWORD` | `export-android`, `publish-play` |
| `PLAY_SERVICE_ACCOUNT_JSON` | `publish-play` |
| `FIREBASE_SERVICE_ACCOUNT` | `deploy-rules` (a *different* project + far narrower role) |
| `IOS_DIST_CERT_P12_B64` / `IOS_DIST_CERT_PASSWORD` | `export-ios` (the Apple Distribution certificate + private key, as a base64 `.p12`) |
| `IOS_PROVISIONING_PROFILE_B64` | `export-ios` (the App Store provisioning profile for `tappa.game`, base64) |
| `IOS_VIEWER_PROVISIONING_PROFILE_B64` | `export-ios-viewer` (the App Store profile for `game.tappa.viewer`, base64) |
| `APP_STORE_CONNECT_KEY_ID` / `APP_STORE_CONNECT_ISSUER_ID` / `APP_STORE_CONNECT_KEY_P8_B64` | `export-ios` (an App Store Connect API key, role *App Manager*, for the TestFlight upload) |

Plus one **repository variable** (the *Variables* tab, not *Secrets*): `APPLE_TEAM_ID`,
the 10-character team ID. It is the on-switch for `export-ios` — a job's `if:` can't
read secrets, so the job runs only when this variable is set, and CI stays green
until the Apple account exists.

`export-android` falls back to an ephemeral keystore when the secret is absent
(with a warning — the APK signature then changes every build, forcing an
uninstall before update). `publish-play` refuses to, because Play App Signing
verifies every upload against the same upload key.

## `publish-play`'s upload step — fastlane `supply`, not `r0adkll/upload-google-play`

`publish-play`'s final step uploads `rally.aab` to Play via `fastlane supply`
(`gem install fastlane -NV` then `fastlane supply --package_name ... --aab ...
--track ... --release_status completed`, with the metadata/image/screenshot
uploads skipped since this project doesn't maintain Play store listing assets
through the API), reading `PLAY_SERVICE_ACCOUNT_JSON` via the `SUPPLY_JSON_KEY_DATA`
env var fastlane's `supply` expects.

Previously used `r0adkll/upload-google-play@v1`, replaced 2026-09-11 after it
failed twice in a row (runs #648, #651) with `This edit has expired, please
create a new Edit.` ~39s into the `.aab` upload, in both cases *after* the
build itself had already succeeded — i.e. the build/signing pipeline was never
the problem. That action opens a Play "Edit" session and performs the upload
as a separate call against the googleapis JS client; the Edit has a short
server-side TTL, and a sluggish upload can lapse it mid-transfer with no retry
built into the action. `fastlane supply` is the actively-maintained tool most
teams migrate to for this exact failure mode. There is no drop-in official
Google Actions replacement — `google-github-actions/upload-google-play` does
not exist, despite sounding like it should.

## iOS and TestFlight

**The Rust viewer on TestFlight.** `export-ios-viewer` reuses the same keychain, certificate and App Store Connect secrets, and installs `IOS_VIEWER_PROVISIONING_PROFILE_B64` the same way (its UUID goes to `VIEWER_PROFILE_UUID`). `tools/build_viewer_ios.sh ipa` archives `ios/project.yml` (manual signing, "Apple Distribution", `APPLE_TEAM_ID`) and runs `xcodebuild -exportArchive` (method `app-store-connect`) to `build/ios-viewer/Viewer.ipa`; `altool` uploads it. Version `0.<commit count>`, build number the commit count, passed on the xcodebuild command line. The project carries what App Store Connect validates: `ITSAppUsesNonExemptEncryption = false`, a 1024px opaque icon in `ios/Viewer/Assets.xcassets`, generated launch screen, portrait only. The job is still `continue-on-error` until a first upload has been seen to succeed. The bundle needs an App Store Connect app record first.

`export-ios` runs on a `macos-15` runner (Xcode is needed to sign and archive), installs
the macOS Godot editor and the export templates, imports the signing certificate into a
throwaway keychain and the provisioning profile into `~/Library/MobileDevice`, then
runs `./build_ios.sh` and uploads `build/ios/tappa.ipa` with `xcrun altool` using the App
Store Connect API key. The `.ipa` is also kept as a workflow artifact.

- **The preset** is `preset.4` "iOS" in `export_presets.cfg`: bundle ID `tappa.game`
  (the same id as the Play package), iPhone only, App Store export method for release.
  The renderer is the project-wide `gl_compatibility` (OpenGL ES 3 on iOS).
- **No account details are committed.** The team ID is stamped into the preset by
  `build_ios.sh` from `APPLE_TEAM_ID`; Godot reads the profile UUID from
  `GODOT_APPLE_PLATFORM_PROVISIONING_PROFILE_UUID_RELEASE`, which the signing step sets.
- **Versions.** Apple only takes dotted numbers, so `build_ios.sh` stamps
  `application/short_version = 0.<commit count>` and `application/version = <commit
  count>` (the build number, which must rise with every upload) — the same count every
  other build uses.
- **Privacy manifest.** Godot writes `PrivacyInfo.xcprivacy` from the preset's
  `privacy/*` options: email address and user ID are collected, linked to the player,
  for app functionality (cloud save, [cloud-save.md](cloud-save.md)), not for tracking,
  and tracking is off. The App Store Connect "App Privacy" answers must say the same.
- **Export compliance.** `ITSAppUsesNonExemptEncryption = false` comes from Godot's own
  iOS `Info.plist` template, so it isn't in `additional_plist_content` (a second copy
  of the key would make the plist invalid). The game only uses HTTPS.
- **No update prompt on iOS.** `UpdateCheck.applicable()` is false there — App Review
  rejects an app that points at a download outside the App Store. See
  [update-check.md](update-check.md).
- **Safe areas** (notch, home indicator) are handled once for all UI by
  `DisplayStretch` — see [rendering.md](rendering.md).

### One-off Apple setup (by hand, once)

1. Join the Apple Developer Program; note the **team ID** (Membership page).
2. Certificates, Identifiers & Profiles: register the App ID **`tappa.game`** (no extra
   capabilities needed); create an **Apple Distribution** certificate (export it with its
   private key from Keychain Access as a `.p12` with a password); create an **App Store**
   provisioning profile for `tappa.game` with that certificate.
3. App Store Connect: create the app (bundle ID `tappa.game`, SKU of your choice), fill in
   the listing, the **privacy policy URL**, the **App Privacy** answers (email address and
   user ID; app functionality; linked to identity; no tracking), and the **age rating**
   questionnaire. Add yourself as an internal TestFlight tester.
4. Users and Access → Integrations → App Store Connect API: create a key with the **App
   Manager** role; download the `.p8` (only offered once) and note the key ID and issuer ID.
5. GitHub → Settings → Secrets and variables → Actions: add the secrets in the table above
   (`base64 -i file | pbcopy` for the `_B64` ones), then the `APPLE_TEAM_ID` variable last
   — that switches the job on.
6. The App Store icon falls back to `icon.svg` (`application/config/icon`). Apple rejects
   an App Store icon with transparency, so if the first upload is refused for that, set
   `icons/app_store_1024x1024` in the preset to an opaque 1024×1024 PNG.

## Gotchas

- **The first Play upload must be done by hand.** The Play Developer API rejects
  the very first upload for a brand-new app; `publish-play` uploads the `.aab` as
  a workflow artifact *before* the Play step precisely so you can grab it when
  that step fails.
- **`deploy-pages` does not publish the game.** `docs/index.html` is a redirect to
  https://tappa.felixwu.me/; the playable web build is what `export-web` deploys to
  Cloudflare Pages. It *does* publish one thing the game reads:
  `docs/version.json`, generated in the job (not committed — its build number is
  the commit count of the commit being released), which is why that checkout uses
  `fetch-depth: 0` like the export jobs. See [update-check.md](update-check.md).
- **Pages needs its source set to "GitHub Actions"** (Settings → Pages), not the
  legacy `/docs` branch build.
- **CI imports one file at a time.** Every "Import project" step appends
  `editor/import/use_multiple_threads=false` to the runner's `project.godot` (never
  committed): on the GitHub runners, compressing a VRAM texture (`grass.jpg`,
  `gravel.jpg`, `sky_field.png`) on an import worker thread sometimes never returns,
  and the import hung for hours. It has to go in `project.godot` because the editor
  (`--import`) ignores `override.cfg`. `timeout 600` stays as a backstop.

## Device checklist

What CI can't see. Run it by hand on each platform before switching over from Godot and before each later release. Platforms: **Web** (desktop Chrome plus iPhone Safari and Android Chrome against the deployed build), **Android** (a release build from Play internal testing), **iOS** (a TestFlight build on a notched iPhone), **Windows** (the release zip on a real machine). Write down the build number, device and result of each row; a row that can't be run on a platform is marked N/A with the reason, not skipped.

How the game does each thing (so a failure points at the right code): audio is `platform::audio` (web: an `AudioContext` that `start_audio` resumes on the first `keydown`, `pointerdown` or `touchend`), lifecycle is `platform::lifecycle` (`FocusLost`, `Hidden`, `Paused` and `Closing` make `app::play` call `persist.flush`; `Resumed` and `Shown` call `persist.cloud.resume`), saves are `platform::storage::Storage` (files in the app data folder natively, `localStorage` on web; each write goes to a temp file and is renamed), safe-area maths is `ui::stretch::safe_insets` (also in `game::shell::display`), fed by `platform::window::safe_area` (iOS `safeAreaInsets`, Android `content_rect`) into `Shell::set_safe_area`, which lays menus, loading and dialogue out inside the safe rect and shifts the HUD and touch controls by the start inset (`hud_logical` for finger positions), and sign-in is `game::cloud::auth` (link from `sendOobCode`, code finished by `sign_in_with_link`; see [cloud-save.md](cloud-save.md)).

| # | Check | Steps | Passes when | Web | Android | iOS | Windows |
|---|---|---|---|---|---|---|---|
| 1 | Background and resume mid-drive | Start the world, drive at speed. Web: switch tab for 30 s. Phones: go Home (or open another app) for 30 s, then return. Windows: minimise for 30 s. | The game comes back without a restart or black screen; the car is where it was left and not launched or flipped; engine audio returns; touch or key input works at once and no key or throttle stays stuck down; the frame rate recovers within a few seconds. | x | x | x | x |
| 2 | Web audio unlocks on the first tap | Open the page fresh (hard reload, no prior interaction); do not click. Then tap or press a key once. Repeat on iPhone Safari with the silent switch off. | No sound and no console error before the first input; engine and menu sound start within a second of the first tap, key or click, and keep playing after a tab switch and back. | x | | | |
| 3 | Fullscreen on and off | Turn fullscreen on in Settings > Display (or the platform's gesture: F11 on desktop), then off. Rotate a phone while on. | The picture fills the screen when on and returns to a window when off, with no stretch, letterbox bars in the wrong place or stale size after rotating; menus and the HUD stay inside the screen; Esc or the setting turns it off again. Desktop and web have the toggle (Settings > Display > Fullscreen, or F11; `Shell::take_fullscreen_request` / `sync_fullscreen`, applied in `app::play`); on Android and iOS the game is always fullscreen, so the button is hidden there. | x | x | x | x |
| 4 | Safe areas on a notched iPhone | On an iPhone with a notch or Dynamic Island, run in landscape both ways (notch left and right) and in portrait if the build allows it. Open the HUD, pause menu, settings and the touch controls. | No text, button, minimap or touch control sits under the notch, the home indicator or a rounded corner; every menu button is fully tappable; the 3D picture may run edge to edge. Spot-check an Android phone with a camera cut-out the same way. | x | x | x | |
| 5 | Save survives a closed tab or killed app | Play until the profile changes (buy or change something, earn money). Then end the app the hard way: close the tab without leaving the page by menu, swipe the app away from the app switcher, or kill the process (Windows: End task). Reopen. | The change is still there, the profile is not reset, and nothing reports a corrupt save. Repeat once by killing it a second after the change, to catch a missed flush; losing at most the last few seconds of driving is fine, losing a purchase is not. | x | x | x | x |
| 6 | Email sign-in link opened from the device's mail app | Settings > Account > Sign in, enter an address you can read on the same device, send. Open the email in the device's mail app and tap the link. Phones: use a store (Play or TestFlight) build, since only those build the link to open the app (`Config::store_build`). Web: the link opens the game itself. | Phone store build: the tap opens the game (not the browser) and signs in. Web: the page loads, signs in, and the address bar no longer shows `?oobCode=` (so a reload doesn't retry a spent code). Windows, and a phone non-store build: the link opens the sign-in landing page showing a code (row 7). All: the account page shows the address as signed in and a cloud save pulls or pushes. A used or expired link shows a plain error and leaves the player signed out. | x | x | x | x |
| 7 | Typing the email and pasting the code | On the account page, type the email with the on-screen or hardware keyboard, send the link, read the code from the landing page in the mail or browser, copy it, return to the game and paste it, then confirm. Also paste the whole link instead of the bare code. | Typing works with the device keyboard on every platform (letters, `@`, `.`, backspace); the code field accepts a paste (Ctrl or Cmd+V on desktop and web, the keyboard's paste on phones) and a pasted whole link works the same as the bare code (`code_from`); a wrong code shows the "Paste the code from the sign-in page." or an error message and can be retried. Paste: `platform::clipboard::get_text` reads the clipboard natively, via JNI `ClipboardManager` on Android and `UIPasteboard` on iOS; on web it starts an async `readText` (the browser may ask permission) and `Shell::poll_paste` types the result in on a later frame via `clipboard::take_pasted`. On Android `Shell::wants_keyboard` makes `Player::frame` show or hide the on-screen keyboard (`platform::window::set_soft_keyboard`), and printable key presses arrive as `DeviceEvent::Text` (winit's key text) because key codes cannot spell `@`. Android deep link: `platform::storage::take_launch_link` reads (and clears) the launch intent's data over JNI at startup and on every resume, and `persist.open_link` finishes the sign-in; it is unverified on a device, as is whether the host's `assetlinks.json` lets `autoVerify` open the app directly. | x | x | x | x |

Run order that avoids rework: 1 and 5 first (they exercise the same flush path), then 2 to 4 (presentation), then 6 and 7 (they need a signed-out profile and a fresh email each time; reuse of a used link is itself a test).

## What the builds ship

`tools/neutral_unshipped.txt` lists the importer outputs in `build/neutral` the Rust game never loads (Godot-side `.glb`/`.gltf` car models, duplicate car textures, other biomes' skies and trees, the map backdrops, unused icons, theme/index/manifest bookkeeping; about 22 MB). `tools/prune_neutral.sh <dir>` deletes them, then runs `pack_textures` so every shipped texture is lossy WebP q90 (shipped textures 17.4 MB -> 2.8 MB; see `features/asset-importer.md`). CI runs it on `build/neutral` right after the asset check in `export-data`, so web, iOS, Android and Windows all take the pruned artifact; `build_rust_android.sh` and `build_viewer_ios.sh` also prune their staged copy so local builds match. Proof of the list: every game file read goes through `platform::load`, and a play session's loads (cars, skies, trees from the bake's `tree_kinds`, icons, npc art, music) were logged; the remaining set equals the loaded set. A path built from ids the list hides shows up as a missing-file error in a native `viewer --play` run, so add new loads to the game, not the list. Still shipped and suspect: `camera_path.tapn`, loaded by `viewer::load_car_as`; `hafren.rec` is needed by `game_loop::load_game` (car, spawn, seed).

**Level files shipped:** `tools/ship_levels.sh <dir>` stages each level's bake, buildings and a copy of the save without `heightWebp` and `treesBin` (the bake replaces them); the iOS, Android and Windows builds and `tools/deploy_pages.sh` use it. The game builds its ground index lists and grass tufts in code (`viewer.rs` `assemble`, `tuft_meshes`).
