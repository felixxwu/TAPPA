# Update check (native builds)

Native builds can ask whether a newer build has shipped and, if one has, raise a single dismissible prompt with a
link to the store they came from. It is one GET, off the boot critical path, and every failure is a silent no-op.

> **Not wired up today.** The title screen was its only host and was deleted. The logic is kept, and
> `crates/app/src/link.rs` `start_update_check` starts the fetch, but nothing calls it or shows the prompt.

| Piece | Where |
|---|---|
| The policy (parsing, the decision, the fetch, the destination) | `crates/game/src/shell/update_check.rs` |
| Starting the fetch on a real HTTP transport | `crates/app/src/link.rs` `start_update_check` |
| The published document | `.github/workflows/deploy.yml` → `deploy-pages` → *Generate docs/version.json* |
| Tests | `crates/game/tests/adaptive.rs` `update_check_parses_builds_and_decides` |

## Which builds check, and where each is sent

| Build | Checks? | Sent to | Why |
|---|---|---|---|
| Windows / Linux (GitHub Release) | **yes** | the latest GitHub Release | nothing updates a downloaded game for the player |
| Android `.apk` (sideload) | **yes** | the latest GitHub Release | a sideloaded APK has no updater |
| Google Play `.aab` | **yes** | its Play listing | Play does not reliably update the app, least of all on a testing track |
| iOS | no | — | App Review rejects an app that points players outside the App Store, and the App Store updates it |
| Web | no | — | `tools/deploy_pages.sh` serves the game from a build-unique `/b/<build-id>/` path and never caches `index.html`, so a browser player is always on the newest build |
| Dev builds | no | — | an unstamped version has no build number |

`applicable_on(headless, web, ios, build)` is the single gate; when it is false no request is made.

**A Play install is never pointed at the GitHub download.** `store_url(play)` returns the Play listing (the https
form, which opens the Play app when installed and a browser when not) and `store_label(play)` says
**"Open Google Play"** rather than "Get the update", because the player still has to press Update themselves.

## What gets compared

Release builds are stamped `0.<git commit count> (<short sha>)` (e.g. `0.61 (b154d5c)`). The commit count is
monotonic, so "is there a newer build?" is an integer comparison. `build_number` reads that integer and returns
`-1` for anything that doesn't parse, which disables the check rather than guessing.

`should_prompt(current, latest, dismissed)` is the whole decision: `latest > current` and `latest > dismissed`.
A "Not now" therefore mutes exactly one build: the next release asks again, relaunching does not. The dismissal
belongs in the device-local settings (excluded from cloud sync, see [save-persistence.md](save-persistence.md)),
because dismissing on a phone says nothing about the desktop install.

## Where "latest" comes from

`https://felixxwu.github.io/TAPPA/version.json` (`VERSION_URL`), published by the release workflow's
`deploy-pages` job:

```json
{ "build": 74, "version": "0.74 (abc1234)", "sha": "abc1234", "url": "https://github.com/felixxwu/TAPPA/releases/latest" }
```

It is generated at deploy time, not committed: the number is the commit count of the commit being released, so
that job's checkout needs `fetch-depth: 0` (a shallow clone would publish `1`).

**`deploy-pages` needs the `release` job**, so a build whose GitHub Release failed is never announced. The job is
`continue-on-error`, so a Pages outage can't turn a good release red. `publish-play` is deliberately not in `needs`:
its failures are slow or manual (review holds, staged rollouts), and gating on it would mute the notice for every
desktop player whenever Play is slow. See [release-pipeline.md](release-pipeline.md).

**Why not Firestore or the GitHub API.** A Firestore document would need a rules change to make a second collection
world-readable plus a CI write credential; GitHub's API is rate-limited per IP, which a phone behind carrier NAT can
trip. A static file on infrastructure we already deploy needs neither.

## The request

`Check::start(transport, current_build)` sends one GET over the cloud `Transport` (the same seam cloud save uses),
with a `?from=<current build>` cache-buster so a CDN can't pin a stale copy. `Check::poll` returns the latest build
once the reply lands; offline, non-2xx, a missing document and a malformed `build` field all read as `-1`,
"no newer build".
