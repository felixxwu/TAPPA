# TAPPA — store & description copy

**This file is the single source of truth for how the game is described.** When the pitch changes, change it here first, then push it out to every surface in the [checklist](#where-this-copy-has-to-go) at the bottom.

---

## Tagline

> **Beat the clock on every stage. Lose a run, keep the money.**

## One-liner (80 chars or fewer: Google Play short description, itch tagline)

> A rally roguelike on one forest: beat every stage clock or the run ends.

## Short paragraph (GitHub About, link previews, press blurb)

> A PS1-style rally roguelike driven on Hafren Forest, rebuilt from real map data. Pick a
> car and drive point-to-point stages back to back against a target time. Beat a stage
> and you bank money and choose a card, repair or a boost; miss one and the run ends.
> Lose the run, keep the money, and come back faster.

## Full description (Google Play, 4000 chars or fewer; itch.io long body)

> **Beat the clock on every stage. Lose a run, keep the money.**
>
> TAPPA is a rally roguelike set on one hand-built level, Hafren Forest, a few
> kilometres of Welsh forestry road. Each run is a string of point-to-point stages on its
> roads, each with a target time. Beat it and you bank money and pick a card; miss it and
> the run ends on the spot.
>
> **The run.** Pick a car, then drive stage after stage. Between stages you choose one
> card: repair the damage you have picked up, or take a boost. The stages get longer
> and the weather changes.
>
> **Damage slows you, never stops you.** Bent steering, a tired engine, a worn damper:
> the car keeps going, just slower.
>
> **Keep what you earn.** Money, cars and Workshop perks survive a failed run.
>
> **Also.** Checkpoint coins to grab off the racing line, keyboard, gamepad and touch.

## Feature bullets

- Point-to-point stages on real-map forest roads, each against a target time
- Repair or boost between stages, never both
- Damage slows the car, it never destroys it
- Lose a run, keep the money, cars and perks
- Keyboard, gamepad and touch

## Words to avoid

`career`, `championship`, `rival`, `opponent`, `podium`, `placement`, `stars`,
`world map`, `HQ`, `Gran Turismo-style` — these all describe the pre-pivot game.
"Leaderboard" is fine, but ONLY about the daily/weekly/monthly challenge; there
are no per-stage global leaderboards any more.

---

## Where this copy has to go

In this repo (update these in the same piece of work as any copy change):

- [ ] [`../README.md`](../README.md) — opening paragraph
- [ ] [`index.html`](index.html) — `<meta name="description">` and Open Graph tags
      on the GitHub Pages redirect (this is what link previews scrape)

Outside this repo (nothing in git controls these — someone has to paste it):

- [ ] **GitHub repo About** — description field + topics (`rust`, `roguelike`,
      `rally`, `racing`) at <https://github.com/felixxwu/tappa>
- [ ] **itch.io project page** — <https://felixxwu.itch.io/tappa>: tagline (the
      one-liner), page body (medium + full), and the "Genre / Tags" fields, which
      likely still say racing/simulation rather than roguelike
- [ ] **Google Play Console** — Main store listing: short description (≤ 80) and
      full description (≤ 4000). Also check the **screenshots and feature
      graphic**: any shot of the deleted 3D HQ, the overworld map or a rival field
      is now a screenshot of a game that doesn't exist
- [ ] **Play Console content/category** — the category and tags may predate the
      pivot too
- [ ] Anywhere the game is linked socially (profile bios, posts pinned to the
      old pitch)
