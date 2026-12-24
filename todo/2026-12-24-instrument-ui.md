# Restyle every menu on one shared frame ("instrument" look)

**Status:** 2026-12-24. Built, every step below. Not measured: what the background blur costs on a phone.

**Depends on:** nothing. The glow it relies on is already in the game (`features/rendering.md`, "Bloom").

**Goal:** every menu shares one frame, one set of parts and one way of working, in the look of a measuring
instrument: pure black panels, thin lines, light tags, pixel type, a soft glow. It shows only things the game already has.

## References

- **Mockups of this version:** [2026-12-24-instrument-ui/](2026-12-24-instrument-ui/), one still per screen.
  `index.html` there shows them all moving; open it in a browser. The numbers and car names in them are
  made up. Where a mockup and this page disagree, this page wins.
- **Where they are drawn:** `source/mockups.js`, on a 640 x 360 grid (one unit is 2 frame pixels), so exact
  sizes can be read from it. `python3 build.py` then `node shoot.mjs`, run in `source/`, remake the page and stills.
- **Where the look comes from:** TOTEMui, https://github.com/iltimasd/totemui (demo: https://totem.iltim.as).
  MIT code for Svelte, so we take the look, not the code.
- **Font:** Jersey 10, the game's own (`fonts/Jersey10.ttf`).

## Decisions

### The user's choices

1. Halfway between two earlier rounds: one filled the screens with new instruments, the other kept today's
   layouts and only changed the paint. Layouts may change so that all menus match.
2. No parts for things the game doesn't have. Dropped: pace notes, hill profile, splits, gap graph, tuning
   knobs, temperature graph, radar, connection traces, key hints.
3. Simple card bodies and a calmer dark background: no grid lines, rulers or level bars in either.
4. The damage report drawn on the car, and the route drawing on the stage briefing, both stay.
5. Keep Jersey 10, at today's sizes: 18 for text, 36 for titles. Departure Mono (TOTEMui's font) and a larger
   Jersey 10 (36 and 54) were both tried in mockups and turned down.
6. Keep panels pure black and solid, not the near-black, slightly see-through ones of the earlier mockups.
7. The ready screen is dark like the others, with a 3D preview of the player's car in the middle.
8. The detail goes into the shared parts around the content (see "Detail on the parts"); card bodies stay plain, and so do the
   top and bottom bars.
9. Card menus (main menu, pick a rally, pick an upgrade) keep today's layout and card size: the selected card in the middle of the
   screen, the others in a row to either side, sliding as the selection moves.
10. The cleared screen keeps today's money count-up: a "Money" line, last in the Earned panel, counts up to the new total as
   the coins burst (`pay_rows` and `paint_burst` in `results.rs`). The money in the top bar
   counts up in step with it, so it doesn't give the total away early.
11. Repair and Upgrade car, on the damage report, are two equal cards side by side in place of the bottom bar, not a lesser and a
   main button. Each has an icon, its name, what you gain in green ("Health 20% -> 100%, radiator fixed" / "Pick 1 of 3 upgrades")
   and what you give up in gold ("No upgrade this stage" / "Start stage 4 on 20% health"). Neither is solid green; the selected
   one has the usual highlight. The radiator is only mentioned when it is broken. The panels above are 400 high to make room.
   The popup that confirms Repair above 50% health (`repair_confirm`) stays.
12. The stage finished screen (`Screen::Finish`) is a timing board at the bottom left, clear of the car: a panel tagged "Stage 3
   finished" with a row each for the player and the opponent, fastest first and the player's highlighted, then the gap at title
   size ("Ahead by" in green, "Behind by" in red). The panel slides in, then the opponent's row and the gap appear. There is
   no bottom bar: Continue sits alone at the bottom right, over the world. A cut penalty adds a red line under the player's row
   ("Includes a 2.50 s cut penalty"). A player stopped because someone else cleared the stage has "DNF" as their time, and the
   red line says why. The mockup shows neither.
13. The stage replay (`Screen::Replay`) has no bottom bar either, only Continue at the bottom right.

### Proposed in the mockups and accepted with them

**Frame**, the same on every menu (sizes in frame pixels at 1280 x 720):

- **Top bar**, 80 high: title at the left (48 in, at 36), a short muted note beside it, money and fullscreen at the right.
- **Bottom bar**, 88 high: Back, or the lesser action, always bottom left; the main action always bottom right.
  No bar when a screen has no buttons, nor on the screens in decisions 11 to 13.
- **Stage strip** (1 to 6) directly under the top bar on every screen between stages. Done stages have a
  dotted green fill with the number on a dark square, so the glow can't wash the number out.
- **Card row:** today's `CAROUSEL`: the same card size and spacing, centred on the selected card and running off the
  screen edges.
- **Content** otherwise is 1184 wide between the bars. Three columns are 384 wide with 16 between them.

**Three parts:**

| Part | Used for | Holds |
|---|---|---|
| Card | big choices: main menu, rally, upgrade | picture or icon, name at title size, one or two lines, one value |
| Row | every list: pause, settings, parts, multiplayer, results | label left, muted note, value or `>` right; a slider sits in the same row |
| Panel | information: briefing, ready, cleared, damage | a light tag with dark text as its heading, then the content |

**Detail on the parts** (moving bits are slow and small, and only on the selected or main thing):

- **Top and bottom bars stay plain:** black with one thin line at the edge. Their buttons and the money box have a plain
  outline; the main button is solid green with the highlight's brackets.
- **Tag:** four fading bars trail off its right end. Section headings above a list have no trail.
- **Panel:** brighter corners on the thin outline.
- **Row:** a bar down its left edge, and a dotted line leading from the label to its value or arrow. When selected, the
  bar turns green, a dotted green fade runs in from it, and the arrow becomes three that light up in turn.
- **Highlight:** the brackets breathe slowly and a glint runs along the green underline.
- **Slider:** a bar of 50 small blocks with a tick every 10%, and a gripped handle.
- **Stage strip:** three short lines link the stages, ticks along the bottom of those to come, and a slow dotted
  sweep through the current one.
- **Label and value lines** (briefing, cleared, ready): a dotted rule with end stops between them.
- **Part slots:** green corners when filled, diagonal hatching when empty.

**One highlight at a time:** the selected thing has a faint green tint, a green underline and corner brackets.
Solid green is only for a main action. A long list has a thin scroll bar at its right.
A screen where you pick a card or row has no "Choose" button, so
what Enter does is never in doubt.

**Text:** 18 for everything, 36 for titles and card names, and only larger multiples of 18 for the big numbers
(time to beat, stage time, money earned, health).

**Colour:** the game's own palette in `ui::theme`, not TOTEMui's pink and teal. Green is selected or good, gold is
money and rewards, red is bad, blue is the performance index.

**Background:** the world, darkened to about 30% and softly blurred, on every menu. Only the driving screen shows it clear.

**Ready screen:** the briefing's layout: fitted parts left, the car turning slowly in the middle with its name and
performance index, this run's upgrades right.

**Driving screen:** same places and sizes as today, repainted: dark map and rev counter with fine lines.

### The remaining screens (accepted 2026-12-24)

- **Map:** redrawn in the look: black ground, dotted green trees, pale roads, grey tarmac, gold buildings. The aim
  mark is a green ring with brackets that snaps to the nearest road. The top bar carries the tip "Pick a road to teleport to".
- **Tune car:** one row per slider. It fills from the middle, with the two ends named on either side. The hint shown when
  the torque split is locked takes that row's place, muted.
- **Wrecked:** the card row with its single Respawn card.
- **Victory:** two panels: the prize car turning over gold rays, and the run's totals. The confetti stays.
- **Join a lobby:** four large cells for the code above the keypad. Join is muted until the code is complete.
- **Popups:** a panel in the middle over the dimmed screen, with its buttons inside it. The button that wipes or deletes
  has red text. The upgrade popup keeps its before and after table.
- **Loading:** black, title, three blocks that fill in turn instead of dots, and the tip.
- **Key bindings:** a row for each action with a keyboard cell and a controller cell; only the cell is highlighted.
- **Touch layouts:** a tall row with the small phone picture, name and how-to. The camera options use the same tall row
  without a picture.
- **Touch controls:** same places and sizes as today, black with brighter corners, dotted green while held. One change: the
  nitrous button is as tall as the gas button and level with it.
- **Stage finished:** decision 12. **Photo mode:** plain Exit and Shoot buttons, where they
  are now; the key list on desktop is unchanged.
- **No picture needed, built from the same parts:** stats and the other settings pages (rows), engines and free roam cars
  (card row), account and cloud prompts (rows and popup), lobby waiting pages (rows), DNF on the cleared screen (red).

## House rules this changes

`features/ui-design-system.md` says otherwise today, so update it in the same work:

- Panels stay pure black but gain a thin outline, and the hard drop shadow goes.
- The centred action row (`Frame::actions`) becomes the bottom bar.

The font, its sizes, pure black panels and the icons stay as they are.

## Where it goes in the code

- **Look:** `crates/ui/src/theme.rs` (`btn_box`, `panel_box`, `mark_selected`, `mark_panel_focused`,
  `default_button_box`) and `crates/ui/src/draw.rs`. Outline, corner brackets, dotted fill and tag
  are new, all in the same single UI draw call.
- **Frame and parts:** `crates/game/src/pages/common.rs` (`Frame`, `card_page`, `list_page`, `slider_row`,
  `grid_page`, `action_tile`, `CAROUSEL`). Most menus are built from these, so they change together.
- **Screens that place things themselves:** `results.rs`, `damage.rs`, `ready.rs`, `roadmap.rs` and `gift.rs` in
  `crates/game/src/pages/`, each with its own `layout` and `paint`.
- **Money and fullscreen:** `paint_money` and `paint_fullscreen_button` in `crates/game/src/hud/chrome.rs`.
- **Arrow:** Jersey 10 has no arrow character. "Level 1 > 2" in the mockups is
  the game's own "Level 1 -> 2".
- **Route drawing:** the stage's `line` (`crates/game/src/world_systems/run/stage.rs`) has the points; `Roadmap`
  doesn't carry them yet, nor the opponent's performance index shown in the mockup.
- **Ready screen's car:** `DrawList::car_preview_big`, as `roadmap.rs` does for the opponent. `Ready` needs the car's id,
  name and index. The preview shows the car as sold, without the player's paint or parts (`features/card-carousel.md`).
  The camera that circles the car in the world is no longer needed on this screen.
- **Damage report:** `DamageReport` already has everything shown. Use its words (`TYRE_WORDS`, `DAMPER_WORDS`).

## Steps

Each step leaves the game playable and has its tests written first.

1. Look: outline, brackets, tag, dotted fill and line, and the one selected style, in `ui`.
2. Frame, card and row in `pages::common`; every page built from them follows.
3. The screens between stages: strip, briefing with route, ready, cleared, results.
4. Damage report on the car.
5. Repaint the map, rev counter and ghost gap.
6. Background blur: built as 13 reads per pixel into a half-size texture, one pass more while a menu is up (`fs_soft` in `bloom.wgsl`).
7. Docs: `features/ui-design-system.md`, `features/menu-navigation.md`, `features/hud.md`.

## What to watch

- **Narrow frames.** The mockups only cover 16:9. Pages must still fit 400 to 500 wide frames
  (`menu_pages_fit_narrow_windows`): drop a row's note first, and stack panels.
- **Empty space.** Text at 18 is small for cards and rows this size. The sizes above are a starting point; tighten
  them if a screen looks bare in the game.
- **Long cars.** At twice its size the preview of The Beast is wider than the middle column. The mockup draws it with
  more room round it (a frame margin of 1.4, not `card_carousel_car_preview_frame_margin`'s 1.15).
- **Centred text.** Some text in the mockups sits off-centre in its box, so don't copy its offsets. In the game, centre text both
  ways in every button, tag, card, row and value box, going by the visible letters rather than the font's line height, then
  round to whole pixels. Check it in the pictures of each screen.
- **Quad count.** The ticks, dots and slider blocks are many small quads. They stay in the one UI draw call, but draw
  dotted fills and dotted lines as one patterned quad, not one per dot.
- **Navigation.** Bottom left and bottom right must be reachable by keyboard and gamepad from any card or row.
  Extend the nav tests, and keep touch targets as large as today's.
- **Blur cost on phones.** Not measured on a phone. On the Mac, at 2400x1080, blurring at half size took it from about
  0.38 ms to 0.04 ms; darkening alone is the fallback. See [2026-12-23-hot-phone-slowdown.md](2026-12-23-hot-phone-slowdown.md).
- **Pause menu order.** `tools/web_check.mjs` reaches Photo Mode by counting Down presses in the pause menu (`DOWN_TO_PHOTO_MODE`), so update it if the restyle reorders that menu.

## Open questions

None.

## Done when

- Every menu uses the shared frame, and no page has its own style for a panel, a row or a selected item.
- Every menu works by keyboard, gamepad and touch, at 16:9 and at 400 wide, with nav tests.
- The user has seen pictures of every screen from the web build.
