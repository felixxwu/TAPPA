---
name: repo-health
description: Use when the user invokes /repo-health, optionally with a job name (full, web, review, mutants, errors, deps, bench, hotspots, functions, recurring, docs) or `loop` (optionally with a model) to keep improving the repo unattended, or asks for a health check of the TAPPA repo. Runs one whole-repo check that /random-improve cannot reach from a single line, fixes what it finds and commits the result without pushing. Fits in a loop next to /random-improve.
---

# Repo Health

One job per run. `<dir>` is this skill's folder. The repo's CLAUDE.md and `features/testing.md` win where they differ from this skill.

## Loop mode

`/repo-health loop` keeps improving the repo until the user stops it. Every pass runs in its own new subagent, so the main context stays small however long the loop runs.

**Starting it:** ask the user once, with AskUserQuestion, which model the subagents should use: Opus (recommended), Sonnet or Haiku. Skip the question if they named one, as in `/repo-health loop sonnet`. Then call the `loop` skill with no interval and the prompt `/repo-health pass <model>`, so the choice survives a context summary. Also start the safety net with CronCreate: recurring, once an hour at an odd minute (such as `17 * * * *`), prompt `/repo-health pass <model>`. A single wakeup that fires during a usage limit is lost; an hourly one tries again.

**`/repo-health pass <model>`** is one pass. The main agent only hands out work and does not read code, diffs or test output. If a subagent from an earlier pass is still running (`ListAgents`), do nothing this time. If one was cut off by a usage limit, follow "Usage limits" first. Otherwise:

1. Run `<dir>/job.sh turn`. It prints four `improve` passes, then the health job that is due. `full` comes every other time with `web` straight after it, so a break is never far from its cause, and `review` once 16 improvements have piled up.
2. Note `git rev-parse HEAD` and `git status --short`, then start one new subagent on `<model>` and wait for it to finish. Never run two at once: they would edit the same files. Its prompt:
   - For a health job: "Run `/repo-health <job>` in this repo. You may run tests. Do the work yourself, without further subagents. Reply in at most five lines: result, commit hash, anything left."
   - For `improve`: "Run `/random-improve` in this repo. You may run tests. Do the work yourself, without further subagents. Then follow the Commits section of `<dir>/SKILL.md`, and run `<dir>/job.sh done improve "<one-line result>"` even if nothing was worth changing. Reply in at most five lines: result, commit hash, anything left."
   - Add to both: "If tests fail and you cannot fix your change, undo only the lines you added, by editing them back, and record that. Never push."
3. Check it with `git log --oneline <old HEAD>..HEAD` and `git status --short`. If the pass left changes of its own uncommitted, send the same subagent back to finish or undo them.
4. Tell the user the result in one or two lines.

**Usage limits.** A limit is a pause, never a reason to stop, ask the user or switch to another model. It shows as a subagent that ends with a limit message instead of its report, or as a turn of your own that was cut off.

1. Start nothing new. Take the reset time from the message and check the clock with `date`, minding the time zone.
2. Call ScheduleWakeup for two minutes after the reset, with the loop's own prompt. It waits an hour at most, so for a later reset wake hourly and only check the clock. With no reset time given, try again every 30 minutes. For a weekly limit do the same, however long it takes.
3. Tell the user once when the loop will carry on. Say nothing more on later wakeups until it does.
4. After the reset, send the same subagent a message to pick up where it stopped, so its half-done edits are finished and not left behind. If it can't be reached, compare `git status --short` with the one noted in step 2 of the pass, and give a new subagent the same job plus the list of files the old one left changed, to finish or undo by editing back.
5. If the limit hits again straight away, go back to 1. A pass cut off by a limit is not a failed pass: record nothing for it until it ends.

**Stopping.** Stop only when the user says so, or when `full` or `web` fails in a way the subagent could not fix; then say what is broken. To stop, call ScheduleWakeup with `stop: true` and delete the hourly job with CronDelete (`CronList` shows its id); otherwise it starts the loop again.

## Steps

1. **Pick the job.** Use the one the user named. Otherwise run `<dir>/job.sh next` from inside the repo: it prints the job done longest ago, `full` first.
2. **Announce it.** Follow the repo's shared-checkout rules: say which files you are taking, and leave alone files that already have uncommitted changes from someone else.
3. **Do the job** as described below. Run long commands in the background with their output in a scratch file, and read only the failures.
4. **Fix at the root cause**, with a test for each behaviour change, then run the tests for the crates you touched.
5. **Record it:** `<dir>/job.sh done <job> "<one-line result>"`. Record only a job that ran to the end, whether or not it found anything.
6. **Commit it** as one commit for the job, following the Commits section.
7. **Report** in a few lines: what was checked, what failed, what you fixed, what is left. Say plainly what you could not run.

## Jobs

- **full**: The check to run before a push. `cargo clippy --release --workspace --all-targets`, then `TAPPA_PARITY_REQUIRED=1 cargo test --release --workspace --no-fail-fast`. The variable makes a test with missing files or no GPU fail instead of passing. If files are missing, run `tools/fetch_bakes.sh` or the import command in CLAUDE.md. Also run `tools/dep_guard.sh` and the checks in `tools/tests/`. Fix clippy errors and the warnings that point at a real problem. Never silence one with `#[allow]` to get to zero.
- **mutants**: Find code that can break without a test noticing. Pick one file with real logic in `physics`, `engine_sim` or `game` (see `job.sh log` for those already done) and run `cargo mutants -p <crate> -f <file> --profile release -o <scratch>`. Add tests for the surviving mutants that would matter to a player and ignore the rest. Never pass `--in-place`: it edits the shared checkout. Its copy leaves out git-ignored files, so tests that need the level bake skip there; check a survivor in level code by hand before you call it untested.
- **errors**: Pick one crate and read each `let _ =` and `.ok();` in its `src`. Handle or log the ones that hide a failure the player or a developer needs to know about. Leave the deliberate ones.
- **deps**: `cargo audit` and `cargo machete`. Grep before you remove a dependency: machete misses ones used only by macros or by another platform. Take security updates that stay within the current version range; report the rest. Check whether the forks in `third_party/` are still needed.
- **bench**: `cargo run --release -p app --bin viewer -- --replay --fixed --label=health`, then read the report it writes to `build/bench-results` for what stands out on its own; no baseline needed. Look at: the owners with the most draws in `draw_breakdown` against the draw-call budget in `features/renderer.md`; which of `scripts` (tick, present, draw) takes most of the frame; and the slowest `frames`, whether they cluster at one moment of the drive and whether physics, scripts or drawing causes them. Trace the worst one to its code and fix it, then replay to show it helped. If nothing stands out, say so and change nothing. Replay twice (about 30 s each) and believe only a slow frame that shows up at the same index in both: other work on the machine causes random spikes. `frames` holds one array per field, not one object per frame. This is the native build: it says nothing about browser-only slowdowns.
- **web**: Check the web game, which native tests cannot vouch for. Build it with `tools/wasm_bindgen.sh && tools/build_viewer_web.sh`, then run `node tools/web_check.mjs play` and `node tools/web_check.mjs replay`, one after the other. Both must print `"ok":true`. Then look at every screenshot in `build/web-check/`: `play` should show the menus, the start line and the car driving; a blank, black or broken picture is a failure even when the check says ok. Fix what is broken. Put the wasm size (`ls -l build/viewer/viewer_bg.wasm`), the time to the first frame and the peak draws in the job result, and look into a jump against earlier results in `job.sh log`.
- **review**: Read what the loop has changed as one set, since each pass saw only its own change. Take the commits after the hash in the last `review` line of `job.sh log`, or `origin/main..HEAD` if there is none. Look for commits that work against each other, near-copies of the same helper, fixes to something that was deliberate (check `features/` and `git log`), tests that pin the wrong behaviour, and docs that no longer match. Fix or revert what is wrong, with `git revert` for a whole commit. A change to how the game plays or feels is the user's to judge: leave it in and list it in `plan/loop-review.md` with its commit hash and how to try it in the game. Record the result as `reviewed to <hash>: <one line>`.
- **hotspots**: Split one big file that changes often (`git log --since='30 days ago' --name-only --format= -- 'crates/*.rs'`, against `wc -l`). Take the worst one nobody else is editing. Write `plan/<file>-split.md` first: its responsibilities, the proposed modules, the order of moves, and the tests that protect each. Then carry it out: add the missing tests against the old code, move one responsibility at a time, and keep behaviour the same. For drawing or simulation code, run old and new on the same input and compare the output; if they differ, also run old against old to see whether the difference was already there. Update the `features/` paths that named the old file. If the split needs a behaviour or design change, stop at the plan and say why.
- **functions**: Split one long function. Take the longest in `crates/*/src` that nobody else is editing and that does several separate things; leave a long flat `match` or table alone, since splitting it only adds jumping around. Before moving anything, make sure tests cover what it must keep doing, and add them if not. Extract pieces that have a name a newcomer would understand, and keep behaviour the same. For drawing or simulation code, also compare the old and new output on the same input.
- **recurring**: Find why the same kind of bug keeps coming back. List every commit of the last 30 days (`git log --since='30 days ago' --no-merges --format='%h %s'`) and pick out the fixes by what each one changed: most don't say "fix", so a title such as "Keep the headlight beam off the bonnet" is one. Where the title leaves it open, read the diff. Group the fixes by cause rather than by file, and take the largest group not yet in `job.sh log`. Name the design that allows it, with at least three fixes as evidence. If one contained change makes that kind of bug impossible or caught by a test, make it. If it needs a wider redesign, write `plan/<cause>.md` and stop there. With no group of three, say so.
- **docs**: Check one file in `features/` against the code: the one changed longest ago that is not yet in `job.sh log`. Verify every path, symbol, flag, command, default and described behaviour. Fix the doc where it is wrong. Where the doc is right and the code is wrong, that is a bug: fix it with a test. Cut what the code already says plainly.

## Commits

- One commit per finished job, on the current branch. Never push: every push to `main` ships to players.
- Stage only the paths this job changed, by name. Never `git add -A` or `git commit -a`.
- If a file you changed also holds someone else's uncommitted work, leave that file out of the commit and say so in the report. If the commit would not build without it, commit nothing and say why.
- Commit only when the tests the job calls for pass. A job that changed no tracked files makes no commit.
- The message says what was wrong and what changed, for this one thing. No AI attribution.

## Limits

- No branch, worktree or push.
- Never `git stash`, `git checkout -- <file>`, `git restore` or `git reset`.
- Never weaken, ignore or delete a test to get green.
- Delete scratch output and any extra build folder at the end.
