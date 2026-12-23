# Update check (native builds)

The policy for asking whether a newer build has shipped and offering a link to it. It is one GET, and every failure
reads as "no newer build".

> **Not wired up today: no build checks or prompts.** The title screen was its only host and was deleted. The logic is
> kept, and `crates/app/src/link.rs` `start_update_check` starts the fetch, but nothing calls it. Wiring it up also needs:
>
> - **the running build's number**: the Rust game has none compiled in (see "What gets compared");
> - **somewhere to keep the dismissed build**: no setting for it exists;
> - **a download for the sideloaded APK**: `store_url(false)` is the GitHub Release, which has no APK in it.

| Piece | Where |
|---|---|
| The policy (parsing, the decision, the fetch, the destination) | `crates/game/src/shell/update_check.rs` |
| Starting the fetch on a real HTTP transport | `crates/app/src/link.rs` `start_update_check` |
| The published document | `.github/workflows/deploy.yml` → `deploy-pages` → *Generate docs/version.json* |
| Tests | `crates/game/tests/adaptive.rs` `update_check_parses_builds_and_decides` |

## Which builds would check, and where each is sent

| Build | Checks? | Sent to | Why |
|---|---|---|---|
| Windows / Linux (GitHub Release or itch.io) | **yes** | the latest GitHub Release | nothing updates a downloaded game for the player |
| Android `.apk` (itch.io sideload) | **yes** | the latest GitHub Release, which is wrong: it holds only the Windows and Linux builds, and the APK is on https://felixxwu.itch.io/tappa | a sideloaded APK has no updater |
| Google Play `.aab` | **yes** | its Play listing | Play does not reliably update the app, least of all on a testing track |
| iOS | no | — | App Review rejects an app that points players outside the App Store, and the App Store updates it |
| Web | no | — | `tools/deploy_pages.sh` serves the game from a build-unique `/b/<build-id>/` path and `cloudflare/_headers` makes the browser recheck `index.html`, so an online player always gets the newest build (offline play: [pwa-offline.md](pwa-offline.md)) |
| Dev builds | no | — | `build_number` finds none in an unstamped version such as `0.0-dev` |

`applicable_on(headless, web, ios, build)` is the single gate; when it is false no request is made.

**A Play install is never pointed at the GitHub download.** `store_url(play)` returns the Play listing (the https
form, which opens the Play app when installed and a browser when not) and `store_label(play)` says
**"Open Google Play"** rather than "Get the update", because the player still has to press Update themselves.

## What gets compared

A release is numbered by its git commit count, which only rises, so "is there a newer build?" is an integer
comparison. `build_number` reads it from `0.61` or `0.61 (b154d5c)` and returns `-1` for anything that doesn't parse,
which disables the check rather than guessing.

The count reaches the packages but not the game: `tools/build_rust_android.sh` sets `versionCode` and `versionName`,
`tools/build_viewer_ios.sh` sets the bundle version, and the desktop builds carry it only in the GitHub Release's tag
and title.

`should_prompt(current, latest, dismissed)` is the whole decision: `latest > current` and `latest > dismissed`.
Storing the latest build as `dismissed` on "Not now" therefore mutes exactly that one: the next release asks again,
relaunching does not. Keep it in `settings` under a key that is not in `PROGRESS_SETTINGS`, so it stays on the device
([cloud-save.md](cloud-save.md)): dismissing on a phone says nothing about the desktop install.

## Where "latest" comes from

`https://felixxwu.github.io/TAPPA/version.json` (`VERSION_URL`), published by the release workflow's
`deploy-pages` job:

```json
{ "build": 74, "version": "0.74 (abc1234)", "sha": "abc1234", "url": "https://github.com/felixxwu/TAPPA/releases/latest" }
```

It is generated at deploy time, not committed: the number is the commit count of the commit being released, so
that job's checkout needs `fetch-depth: 0` (a shallow clone would publish `1`). The game reads only `build`.

**`deploy-pages` needs the `release` job** (and `export-web`), so a build whose GitHub Release failed is never announced. The job is
`continue-on-error`, so a Pages outage can't turn a good release red. `publish-play` is deliberately not in `needs`:
its failures are slow or manual (review holds, staged rollouts), and gating on it would mute the notice for every
desktop player whenever Play is slow. See [release-pipeline.md](release-pipeline.md).

**Why not Firestore or the GitHub API.** A Firestore document would need a rules change to make one readable without
signing in, plus a CI write credential; GitHub's API is rate-limited per IP, which a phone behind carrier NAT can
trip. A static file on infrastructure we already deploy needs neither.

## The request

`Check::start(transport, current_build)` sends one GET over the cloud `Transport` (the same seam cloud save uses),
with a `?from=<current build>` cache-buster so a CDN can't pin a stale copy. `Check::poll` returns the latest build
once the reply lands; offline, non-2xx, a missing document and a malformed `build` field all read as `-1`,
"no newer build".
