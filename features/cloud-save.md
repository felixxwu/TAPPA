# Cloud Save (optional account)

An **optional** account backs the player's profile up to Firebase so it can continue on another
device. Signing in is never required; every failure here degrades to "you keep playing locally".

**Tests:** `crates/game/tests/cloud.rs` (a fake Firebase server behind the `Transport` seam: sign-in,
upload, adopt, conflict, backoff, refresh, deletion, app links, guest sign-in),
`crates/game/tests/persist.rs` (the wipe and reboot, a wipe reaching another device, empty and partial cloud saves), `crates/game/tests/save.rs`.

The local `profile.json` stays the **source of truth for the running session**
([save-persistence.md](save-persistence.md)). The cloud holds a copy.

Backend: Firebase project **`tapparally`**, over the **REST APIs**: Identity Toolkit for auth,
Firestore for the document. REST behaves the same on web, desktop and mobile.

## Layout

| File | Responsibility |
|---|---|
| `crates/game/src/cloud/mod.rs` | `Cloud`, the facade the game talks to: boot, `tick`, the account actions (each returns an `Op<Out>` to poll), account deletion, `multiplayer_auth`. Emits `Event`s. |
| `crates/game/src/cloud/codec.rs` | `Config`: project id, API key, endpoint builders, continue URLs, `device_tag`. With `FIREBASE_AUTH_EMULATOR_HOST` / `FIRESTORE_EMULATOR_HOST` set (`with_emulators_from_env`) every endpoint points at the local emulators. Also the Firestore value encoding and `update_mask`. |
| `crates/game/src/cloud/net.rs` | `Transport` (the test seam; the app's is `HttpTransport` in `crates/app/src/link.rs` over `platform::http`), `Rest` (JSON requests with a `TIMEOUT_SEC` timeout), and `Tasks`, a tiny executor polled once per tick. |
| `crates/game/src/cloud/auth.rs` | `Auth`: email-link sign-in, token refresh, the stored session, error text (`message_for`). |
| `crates/game/src/cloud/sync.rs` | `Sync`: the document, the conflict model, debounce and backoff. |
| `crates/game/src/cloud/busy.rs` | The "talking to the cloud" cover's minimum time and failure text. |
| `crates/game/src/persist.rs` | `Persist`: owns the `Cloud`, ticks it each frame, starts it at boot, runs the wipe. |
| `crates/game/src/pages/account.rs` | `Driver` / `drive`: runs the account page's commands and shows back what the cloud says. |
| `crates/game/src/pages/settings.rs` (`account_page`), `pages/conflict.rs` | The Account page and the conflict popup. |
| `firestore.rules` | Security rules, kept in git and deployed by CI. `users/{uid}` is owner-only; `rooms/{code}` and its `signals` serve multiplayer; everything else is denied. |
| `firebase.json` / `.firebaserc` | Point the Firebase CLI at `firestore.rules` and `tapparally`, and set the emulator ports (Auth 9099, Firestore 8080). |
| `.github/workflows/deploy.yml` → `deploy-rules` | Deploys the rules when they change. |

`Cloud` works on the game's `Profile` by swapping it in for the length of `tick`; `Profile` knows
nothing about the cloud. It reports through two counters: `changes` (bumped by `Profile::save(true)`)
asks for a push, `flushes` (bumped by `Profile::flush_and_sync`) asks for an immediate one.

## What the upload carries

The uploaded blob is the profile document with only the progress part of `settings`
(`profile::PROGRESS_SETTINGS`: `level_money`, `level_cars`, `level_car`, `level_rally`, `run_stats`,
`garage`, `run_saved`, `car_tuning`; `Sync::push_inner`). Everything else in `settings` is a device preference and
never travels; the free-roam spot stays on the device too. Writing a progress key marks the profile unsynced
(`Profile::set_setting`), and a downloaded profile takes the cloud's progress keys while keeping this
device's other settings (`Profile::adopt_profile`).

## Authentication

**Email-link sign-in** is the only account method. No password, no OAuth client:

1. `Auth::send_sign_in_link` posts `accounts:sendOobCode` (`Config::sign_in_link_body`:
   `requestType: EMAIL_SIGNIN`, `canHandleCodeInApp: true`, a `continueUrl`) and stores the address as
   `pending_email` in `auth.json`, so the code can be finished after a restart.
2. Firebase emails a link to the continue URL with `?oobCode=` appended:
   - **Web:** the link opens the game itself (`WEB_GAME_URL`). `platform::storage::take_page_query`
     reads the query at startup and strips it with `history.replaceState`, so a reload doesn't retry a
     spent code; `Persist::start` hands it to `Cloud::open_link`.
   - **Store builds on iOS and Android** ask Firebase for an app link instead (`iOSBundleId` /
     `androidPackageName` and `linkDomain`); on Android `platform::storage::take_launch_link` reads the
     opening link. Firebase Hosting wraps the sign-in link in that one's `link` parameter
     (`/__/auth/links?link=...`), which `auth::code_in_link` unwraps.
   - **Other native builds:** the link opens `docs/sign-in.html`, served at `SIGN_IN_LANDING_URL`
     (`/sign-in`), which shows the code with a copy button; the player pastes it on the Account page.
     `auth::code_from` also accepts a whole pasted link.
3. `Auth::sign_in_with_link` posts `accounts:signInWithEmailLink` and adopts the session
   (`identity_call`). The address falls back to `pending_email`; if that's missing (link opened on
   another device) the page asks for it, and the code waits in `Cloud::link_code`. It also waits there when the
   link is opened offline. Pressing "Sign in" with an empty code field uses the waiting code. How an
   opened link went reaches the page as `Event::AccountMessage` (empty on success). A sign-in to a
   different account than before resets the sync state (`Sync::reset_for_account`), then pulls.

Both continue URLs are constants in `codec.rs` and nowhere else. They point at the Cloudflare Pages
site ([release-pipeline.md](release-pipeline.md)); if `tappa.felixwu.me` is not one of Firebase Auth's
authorised domains, `sendOobCode` fails with `UNAUTHORIZED_DOMAIN`, which the page reports plainly.

**There is no guest cloud save.** A guest account's only credential would sit on the device beside
the profile it insures, so losing the device loses both. The anonymous sign-in that does exist
(`Auth::guest`, `guest_auth.json`) is only for multiplayer (`Cloud::multiplayer_auth`), which needs a
uid for its Firestore rooms; it never syncs a profile.

### Credential storage

Tokens live in **`auth.json`** (`AUTH_KEY`) in the save store, never in the profile. `auth.json` holds
the refresh token, uid, email and pending address; the short-lived id token is kept in memory only.
A refresh rejected with a 4xx signs out and reports `Event::AuthLost`; a 429, 5xx or network failure
keeps the session. A refresh answered after the player signed out or changed account is dropped, so it
can't sign the old account back in.

## The Firestore document

One document per user: `users/{uid}`.

| Field | Type | Meaning |
|---|---|---|
| `profile` | string | The profile JSON (settings cut to the progress keys) |
| `schema_version` | integer | `save::SCHEMA_VERSION` at write time |
| `revision` | integer | +1 per successful push |
| `updated_utc` | string | For display only |
| `device` | string | `web` or the OS name (`Config::device_tag`), for the conflict prompt |

The profile is **one opaque blob**, so a download goes through the same `migrate` + `sanitise` as a
file on disk (`Profile::adopt_profile`), with no field mapping to keep in step with the schema.
`sync::to_document` / `from_document` build the shape; `codec.rs` does the value tagging. Firestore
sends `integerValue` as a JSON **string**; `codec::int_field` parses it (reading it as a number would
give 0 and break every revision comparison). A `PATCH` always carries `updateMask.fieldPaths`,
without which Firestore replaces the whole document.

## Conflict model: revisions, not clocks

Device clocks disagree, so ordering uses the first two of these profile fields (declared in `save::default_profile`):

- **`cloud_revision`**: the document revision this profile last agreed with. Only trusted when
  `cloud_uid` is the signed-in account (`Sync::agreed_revision`), else 0.
- **`unsynced`**: does this device hold changes the cloud has not accepted? **Persisted**, so
  offline progress still reads as unsynced after a relaunch.
- **`cloud_upload_hash`**: a hash of the last `profile` text this device sent, written to disk before
  sending. An upload can land while its reply is lost (the game closes, or the connection drops), which
  leaves `cloud_revision` one behind. When the cloud copy's text has this hash,
  `Sync::pull` takes its revision as agreed first, so the player isn't asked to choose between two
  copies of their own save. It is the content, not the time and device tag, because two browsers share
  a tag and can upload in the same second by their own clocks.

`Profile::save(true)` sets `unsynced`; `mark_synced` clears it and writes at once. `save(false)`
(every `set_setting`) writes without touching it.

`Sync::pull` decides:

| Cloud | Local | Action |
|---|---|---|
| No document (404) | any | Push local |
| `revision <= cloud_revision` | clean | Nothing |
| `revision <= cloud_revision` | unsynced, blank, and the cloud has progress | Conflict: ask |
| `revision <= cloud_revision` | unsynced | Push |
| `revision > cloud_revision` | clean | Download and apply |
| `revision > cloud_revision` | unsynced and blank, cloud has progress | **Take the cloud copy** without asking (writing `profile.json.conflict.bak` first) |
| `revision > cloud_revision` | unsynced | Conflict: ask |
| `schema_version > SCHEMA_VERSION` | any | Refuse, and hold off background pushes (`remote_refused`) until a pull reads a document this build may replace |
| `schema_version < SCHEMA_VERSION` | any | Overwrite with local at `revision + 1` (an older profile would be reset anyway) |
| blob unreadable | any | Report; never overwrite it (same hold) |

"Blank" is `!has_progress`: more than one owned car, any bought part counts as
progress. A blank profile is never offered as an equal choice against a real one; the second row
covers a wipe made while signed out, which keeps the old `cloud_revision`.

The conflict popup (`pages/conflict.rs`, opened by `Menus::show_conflict` as soon as
`Event::ConflictDetected` arrives, never mid-run) shows `describe_profile` summaries ("2 cars") and offers:

- **Decide later** (default and Back): `Sync::resolve_later`; sync stays paused and the Account page
  shows "Resolve sync conflict", which opens the popup again, for as long as `Cloud::has_conflict`.
  "Sync now" opens it again too; a check that finds a conflict counts as having worked, so no error is shown.
- **Use cloud**: `resolve_use_cloud`, local only: writes `profile.json.conflict.bak`, then applies the
  already-downloaded copy.
- **Keep this device**: `resolve_keep_local` first re-reads the cloud copy; if it moved, the player
  is asked again, and if it's unreadable or newer, nothing is uploaded. Offline, nothing changes and the
  prompt comes back with the connection. Otherwise it backs the cloud
  copy up to `.conflict.bak` and pushes at `remote.revision + 1`, seating `cloud_uid`.

`.conflict.bak` is separate from the rolling `.bak`, which the next ordinary write consumes.
A replaced profile raises `Event::ProfileReplaced` and bumps `Profile::replacements`, which
`Persist::frame` sees and re-applies to the running game with the same steps as at startup (`Persist::apply`).

## A newer save waits for the menus

The two `revision > cloud_revision` rows that apply the cloud copy, and every conflict, happen only while the player is in the
menus. `Persist::frame` tells the sync so each frame (`Cloud::set_may_land` from `WorldSystems::in_menu`). In a run (driving,
replay, spectating, between stages) or free roam, `Sync::pull` puts the copy aside in `State::held` instead:

- The profile, the car and the run stay as they are, and nothing is uploaded over the waiting copy. The local file is still written.
  The Account page says "A newer save loads in the main menu."
- A still newer copy found by a later check replaces it. A failed check leaves it.
- Back in the menus `Sync::land_held` applies it. If the player made progress meanwhile, both sides have
  moved, so the conflict popup asks which to keep. A run always counts as progress (`run_stats`); free roam alone doesn't.
- **Use cloud** pressed mid-run (the popup opened from the pause menu's Account page) waits the same way and isn't asked again.
- Signing out, or a wipe on this device, drops it. Quitting loses nothing: the next launch finds the copy in the cloud again.
- **A wipe from another device doesn't wait.** A blank cloud copy over a clean local save with progress applies at once, and
  `Game::abandon_to_menu` first ends the run or free roam and leaves the lobby.

`Persist::record` writes only values that differ from the stored ones, and a save that was just taken in isn't recorded again,
so doing nothing never counts as progress and never causes a prompt.

## Sync triggers

- **Push** is debounced `PUSH_DEBOUNCE_SEC` (8 s), a max-wait: more changes don't restart it. A flush
  (`Profile::flush_and_sync`, on every platform's going-away event; see save-persistence.md) pushes at
  once. Neither happens while a newer copy waits for the menus. Every upload goes through `pull`, so a newer cloud copy raises the prompt instead of being
  overwritten.
- A change made while an upload is in flight keeps `pending` and re-arms the debounce rather than
  being marked synced.
- **Pull** happens at boot (`Cloud::boot`, after `Auth::restore`; nothing waits for it), at sign-in,
  on "Sync now", and when the app comes back (`Cloud::resume` on `Lifecycle::Resumed` / `Shown`). A pull
  first waits out any upload in flight, so it never compares against this device's half-landed write.
- A reply that arrives after the player signed out or changed account never touches the new account's save:
  `Sync::still_syncing` drops a check, and an upload is noted under the account it was sent for.
- **Nothing syncs while playing back recorded input** (`--play --inputs=file`): `Cloud::set_suspended`
  in `crates/app/src/play/startup.rs`.
- Failures (network, 429, 5xx) back off from `BACKOFF_START_SEC` (2 s) doubling to `BACKOFF_MAX_SEC`
  (60 s), jittered by `gdcompat`'s `cloud_sync` stream, until a sync succeeds (`Sync::go_offline`). A
  failed check is retried even with nothing to upload, so a game started offline still picks up a newer
  cloud copy, or uploads the last session's progress, once the connection is back. The upload queue is one
  "pending" bit: the payload is always the whole current profile, so a retry never sends stale data.

## The progress wipe clears the cloud too

Settings → Account and progress → Reset progress → Wipe all progress. The confirm body adds `CLOUD_WIPE_NOTE` while signed
in (`menus::wipe_body`). `Persist::new_game` erases the progress settings, resets the profile
(`Profile::reset_new_game`, which keeps `cloud_revision` / `cloud_uid` so the push lands above the old
cloud copy) and calls `Cloud::publish_local_wipe` → `Sync::push_wipe`: wait out any upload or check, drop any
conflict, read the cloud's revision (another device may have moved it on) and force-push the blank profile
above it, so every other device takes the wipe. The blank profile names the starting money, cars and driven car
(`Persist::record`): `Persist::apply` keeps the running game's money and cars when a cloud save lacks those keys, so an
empty or partial save can't take them, and a wipe has to say what it resets them to. A check already under way when the wipe happens is dropped
(`Profile::replacements` moved), so it can't bring the old progress back. Signed out it does nothing.

The menu stays up under the busy cover ("Wiping your progress…" / "Clearing your cloud save…",
`Menus::busy_text`, at least `MIN_COVER_VISIBLE_SEC`). When the cover is down, success or a
signed-out wipe sets `Persist::reboot`; a failure opens `account::wipe_failed()` ("it may come
back"), whose OK reboots. The reboot (`play.rs` `frame`, `Shell::reboot`) flushes the save, drops the
`Game` and its jobs, and runs the normal launch again; `Persist::start` skips the cloud boot the
second time.

## Deleting the account

Settings → Account → **Delete account** (a confirm first), in `Core::start_account_deletion` /
`confirm_account_deletion` / `finish_account_deletion`:

1. **Stop sync** (`Sync::stop`: `enabled = false`, then wait out any push or pull), so nothing can
   recreate the document.
2. **Re-authenticate if needed.** `accounts:delete` refuses an old sign-in. When `signed_in_at` is
   older than `RECENT_SIGN_IN_SEC`, the game emails a fresh link (always to the landing page, so the
   code comes back here) and shows a code field. That sign-in neither pulls nor pushes; a code for a
   different account aborts without deleting anything, and that account then syncs as after any sign-in.
3. **Delete the document** (`Sync::delete_document`; a 404 counts as done).
4. **`accounts:delete`** (`Auth::delete_account`).
5. **Sign out**, clearing `auth.json`.

A failure before the document is gone cancels, turns sync back on and checks the cloud at once
(`Sync::restart`), so progress made while it was off is uploaded. A failure at step 4 leaves sync off until
restart, so pushing can't bring the document back. Cancel on the code form cancels. The local
profile is never touched.

## UI

**Settings → Account** (`account_page`) is the only host. Signed out: a line about the account, an
email field, "Email me a sign-in link", a code field and "Sign in"; each empty field shows a dim hint of what goes in it
(`Kind::TextField`'s `hint`; look check `--ui-shot=settings_account`; on touch a field opens its own page, [menus.md](menus.md)). Signed in: the email, sync
status, "Resolve sync conflict" until one is settled, Sync now, Sign out, Delete account. While a
deletion waits for its link: a code field, Delete account, Cancel. While a call is in flight the page
shows "Working..." and the busy cover (`Menus::tick_busy`) blocks input; failures show as the
server's own words or `busy::GENERIC_FAILURE` (`busy::failure_text`). Signing out never touches the
local profile.

## Setup prerequisites (console work)

1. Authentication → Sign-in method → enable **Email/Password** with **Email link (passwordless
   sign-in)**, and **Anonymous** for multiplayer.
2. Firestore → create the database (Native mode). The rules deploy is automated (below).
3. Auth → Settings → **Authorised domains** → add `tappa.felixwu.me`.
4. `tools/deploy_pages.sh` copies `docs/sign-in.html` into every web deploy, so it is served at
   `/sign-in` (Pages redirects `/sign-in.html` there and keeps the query string).
5. Optionally edit the sign-in email template (Auth → Templates).

### The rules are deployed by CI, and a broken file fails silently

`deploy-rules` in `.github/workflows/deploy.yml` deploys `firestore.rules` on pushes to `main` that
change it (and on manual dispatch, for the first deploy). A rejected deploy leaves the console serving
the last good rules, so nothing visible breaks while the live policy drifts from the committed one:
check that job's log after editing the file. The job has no `needs`, so a rules failure can't stop a
release, and it decides "did the rules change" itself by diffing the push range, erring towards
deploying.

**One-time setup:** a service-account key in the `tapparally` GCP project with **Firebase Rules
Admin** (`roles/firebaserules.admin`), as the `FIREBASE_SERVICE_ACCOUNT` repository secret (not the
Play key). Until the first deploy, a new database denies everything: sign-in works and every sync
fails with a 403, which `Sync` reports as "Check the Firestore rules".

The **API key is public by design**: it identifies the project and authorises nothing.
`firestore.rules` is what protects the data.

## Manual verification (needs a human)

- [ ] Two-device round trip: progress on desktop → sign in on phone → it appears.
- [ ] Genuine divergence: play offline on both, reconnect, confirm the prompt.
- [ ] Airplane mode mid-session: no hang, no data loss, sync resumes.
- [ ] Email link sign-in on web (link opens the game) and native (paste the code).
- [ ] Delete account, both fresh and after five minutes (re-auth link); the document and the Auth
  user are gone in the console.
