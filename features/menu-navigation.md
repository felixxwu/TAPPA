# Menu navigation (keyboard / gamepad)

**Sources:** `scripts/menu_nav.gd` (`class_name MenuNav` — the flat-menu framework:
`attach`, `of`, `is_on_screen`, `is_text_editing`,
`input_blocked`) and `scripts/ui_theme.gd` (`focus_grab`,
`first_focusable`, the focus stylebox that paints the cursor).

**Tests:** `tests/headless/test_menu_nav.gd`, `tests/headless/test_menu_page.gd`

Every menu in the game is navigable with **up / down / left / right / enter / back**, on
keyboard *and* controller, alongside mouse / touch. This doc is the framework; the screens
themselves are in [menus.md](menus.md).

> **This is a project rule, not a nicety** (CLAUDE.md): when you ADD a menu or CHANGE an
> existing one, wire its navigation in the SAME piece of work and add or update a nav test.
> Don't ship a menu reachable only by pointer.

## One regime: `MenuNav` over native focus

Every menu is a flat widget tree on a `CanvasLayer` and every one of them uses **Godot's
native focus**, wired by the `MenuNav` framework so a menu author doesn't hand-roll (or
forget) the per-widget setup.

> There used to be a second, spatial regime for the deleted diegetic 3D HQ. **Every menu in
> the game is a flat widget list now**; if a future screen needs a non-widget-grid navigation
> model, write it up here as its own regime.

**What `MenuNav.attach(root, {first = ..., on_back = ...})` does, once:**

1. **Focus** — walks `root` and sets every interactive Control to `FOCUS_ALL` (a widget
   opts OUT with the `menu_nav_skip` meta).
2. **Grab** — deferred-grabs the cursor onto `first` (or the first focusable descendant,
   also when `first` can't take focus — an empty `CardCarousel` is `FOCUS_NONE` until its
   first `add_card`, so an empty list's page opens on its `< Back`), and re-grabs whenever
   the menu is re-shown.
3. **WASD** — fills the one gap in Godot's defaults: the built-in `ui_up/down/left/right`
   actions bind arrow keys + D-pad + left-stick but **not WASD**, so `MenuNav` translates
   the game's `menu_up/down/left/right` actions (which bind W/A/S/D) into focus-neighbour
   moves. Native `ui_*` still consumes arrows / stick / D-pad in the GUI phase *before*
   `_unhandled_input`, so only the WASD presses reach `MenuNav` — no double-movement, and
   no fragile `project.godot` surgery. **On a slider** (any `Range`) left/right instead
   *adjusts the value* by its `step` rather than moving focus, so the cursor merely
   resting on a slider is enough to change it — up/down still move focus off to the next
   row. **A widget that owns its own left/right** gets first refusal before the slider
   case: if `focused.has_method("menu_nav_handles_side")`, `MenuNav` calls it and stops —
   the method returns `true` when it consumed the press, `false` to fall through to
   normal focus-neighbour movement (so up/down can still leave the widget).
   `CardCarousel` ([card-carousel.md](card-carousel.md)) is the user: every card-list menu is
   one focusable carousel, where left/right move the selected card instead of moving focus to
   a sibling widget, and up/down leave it for the `< Back` button under the cards. Named
   generically rather than special-casing `CardCarousel` here, so the next such widget
   needs no framework change either.
4. **Back** — routes **both** `ui_cancel` **and** `menu_back` to `on_back` (omit it and
   the host keeps its own back handling).
5. **Scroll-follow** — switches every `ScrollContainer` under `root` to `follow_focus`,
   so directional nav onto a row that's scrolled out of view auto-scrolls it into view
   (`follow_focus` is a no-op when nothing overflows, so it's safe everywhere).

`MenuNav` goes inert while its `root` is hidden — including a hidden `CanvasLayer` ancestor
(`Control.is_visible_in_tree()` alone misses that), so a hidden overlay never steals input
from whatever is behind it.

**One owner for opening focus.** A menu that attaches `MenuNav` must **not** also fire its
own `UITheme.focus_grab` when it opens. Showing the root fires `visibility_changed`, which
the framework already answers; a second grab from the host silently wins on the same
deferred flush, so any change made *through* `MenuNav` looks like it did nothing.
`pause_menu.gd::open()` shipped exactly this bug once — its `_show_settings(false)` call
grabbed the Settings row unconditionally, even when the menu had never been showing
Settings, and only the host's extra re-grab hid it. `_show_settings` now grabs only on a
genuine *return* from the sub-panel.

**Gamepad select / back.** Godot's built-in `ui_up/down/left/right` ship with D-pad +
left-stick bindings, but `ui_accept` and `ui_cancel` ship with **keyboard only**
(Enter/KP-Enter/Space, and Esc). Since a focused button fires on `ui_accept` and back
routes through `ui_cancel`, a controller could move the cursor but neither select nor go
back until `project.godot` `[input]` adds the face buttons: **`ui_accept` → gamepad
button 0 (A)** and **`ui_cancel` → gamepad button 1 (B)**, alongside the keyboard defaults.
This is the single global fix that makes *every* menu gamepad-selectable and
gamepad-back-able — no per-menu wiring — because every back path already runs through
`ui_cancel` (host handlers) or `MenuNav`'s `on_back` (which also listens for `menu_back` =
B). Guarded by `test_menu_nav.gd` → `test_accept_and_cancel_have_a_gamepad_button`.

`ui_accept` fires the focused control and the **focus highlight is the theme's `focus`
stylebox**, which `tools/build_ui_theme.gd` defines to match the **hover** look — so a
focus cursor and a mouse hover read identically (see [ui-design-system.md](ui-design-system.md)).
`UITheme.focus_grab(ctrl)` is the guarded, call-deferred grab helper (grab a specific
control); `UITheme.focus_grab(UITheme.first_focusable(root))` seats the
cursor on the first focusable control under a root. `UITheme.first_focusable` skips any
control in a **dying subtree** (an ancestor `queue_free`d this frame) — a rebuild that
frees whole row containers leaves their descendant buttons not-yet-`is_queued_for_deletion()`
themselves, so a deferred grab that ignored ancestors would land on a doomed button and lose
focus next frame.

**Live `MenuNav.attach` callers today:** the shared `SettingsMenu` (rows + bottom action
button — backs both the title-screen Settings page and the pause menu's), the **pause**
menu (its card list, and the Settings page), `ConfirmPopup`
(the modal layer — see [modals.md](modals.md)), the HUD's **stage-complete panel**'s single
`NEXT` button (`hud.gd`, [hud.md](hud.md)), and `AccountMenu` ([cloud-save.md](cloud-save.md)). Free roam's menus attach it too:
the title screen, the rest-stop page and the world pages (map, stats) — each card page with
`{first = <its CardCarousel>}`.

> **When you add or change a menu, wire its navigation in the same piece of work.** Call
> **`MenuNav.attach(root, {first = <button>, on_back = <Callable>})`** once after building
> it — the framework makes the widgets focusable, seats + re-seats the cursor, fills the
> WASD gap, and routes `ui_cancel`/`menu_back` to `on_back`. Omit `on_back` if the host owns
> "back" itself (e.g. a toggle handler); mark a widget with the `menu_nav_skip` meta to leave
> it `FOCUS_NONE`. Add a nav test (see `tests/headless/test_menu_nav.gd` /
> `test_pause_menu.gd` for the shape).
>
> **Attach ONCE, not on every state change.** `attach` defers a focus **grab**, so
> re-attaching to refresh something (typically to keep an `on_back` route alive after a
> rebuild) yanks the cursor to the first control every time. The fix is for the page to
> **own** the thing that was being refreshed and re-apply it from its own `rebuild()`, so
> `attach` runs once per build and nobody re-attaches from outside.

**Esc over the map's All Delivery Jobs page.** Esc is bound to both `pause` and `ui_cancel`, and
the pause menu would take the `pause` half and open over the map. `LevelView._input` catches
`pause` while that page is up (and no shop / point page owns the screen) and closes the page back
to the map, the same as `< Back` and pad B. Guarded by `test_level_view.gd`.

## Nested card pages: the level's part pages

`RestStopPage._card_page` gives each page a Back that steps one level: part page → Shop → closed
(or closes straight away from the page it was opened on). Guarded by `test_level_view.gd` and
`test_level_shop_specialties.gd`.

## `TextField` and the WASD/typing seam

`scripts/text_field.gd` (`TextField`) is the project's only text input — a labelled
`LineEdit`. Making typing coexist with a menu driven by bare letter keys took four things:

- **`MenuNav._make_focusable` walks `LineEdit` too**, not just `BaseButton` and `Slider` —
  otherwise a form is unreachable without a mouse.
- **Up/down leave the field, left/right stay caret movement.** `TextField.wire_column([...])`
  chains a form's controls explicitly (top and bottom do not wrap) rather than relying on
  Godot's automatic neighbour search.
- **WASD is safe by construction**: a focused `LineEdit` consumes printable keys in the GUI
  phase, before `_unhandled_input`. **Esc is not**, so `MenuNav._unhandled_input` turns
  Back-while-typing into "stop typing, cursor stays on the field" instead of "leave the page",
  via the shared **`MenuNav.is_text_editing()`** static. That asks `LineEdit.is_editing()`,
  not just focus: since Godot 4.4 a field the cursor merely rests on is not being typed into,
  so Back there leaves the page like on any other row.
- **Enter / gamepad A start typing.** A keyboard-focused `LineEdit` only enters edit mode on
  Enter (`ui_text_submit`), so `TextField._on_line_input` calls `edit()` on `ui_accept` too —
  otherwise a pad can reach a field but never type in it.
- **Enter submits** (`submitted` signal) — on a phone the on-screen keyboard can cover the
  button, so this is sometimes the only way to submit at all. `virtual_keyboard_enabled` is
  on for Android/web.

Note that **Space is both `ui_accept` and a legal character in a text field**; the focused field
consumes it first, so typing wins. Covered by `tests/headless/test_text_field.gd`.

## A third pattern: the single-action screen

A screen whose menu offers exactly **one** action needs neither `MenuNav` nor a focus ring,
because there is nothing to move a cursor between: the button stays `FOCUS_NONE` and the
screen's own `_unhandled_input` fires the action on `menu_select` (plus a screen touch / left
click).

**There is no live instance today** (the deleted wreck screen was the canonical one). The
pattern is kept written down because it is the right shape the next time a one-action screen
appears, and because of two obligations that are easy to miss:

- **Gate on the phase.** The wreck screen only accepted the input once its orbit had begun,
  so a press during a lead-in animation couldn't skip past the screen entirely. Any
  press-anything screen with a lead-in needs the same guard.
- **Test the input ACTION, not the button's `pressed` signal.** Those are separate code
  paths, so `pressed.emit()` alone leaves the keyboard/gamepad route unexercised — exactly
  the kind of pointer-only menu the project's nav rule forbids.

Reach for this only at one action. At two, use `MenuNav.attach`.

## Menu-flow replays (keyboard and gamepad)

**Sources:** `benchmark/menu_flow.gd` (`class_name MenuFlow`) + `benchmark/menu_flow.tscn`, the script
`benchmark/flows/menus.json`.
**Tests:** `tests/headless/test_menu_flow_log.gd` (the log-line builder on a hand-built page, not the flow).

A log of how every menu page responds to the keyboard and gamepad. It boots
`Scenes.WORLD` the way a deterministic level replay does (`Benchmark.active` + `golden`, the blank fixture profile,
`RngStreams.reseed`, streaming on the main thread) at a fixed 1280×720 logical frame (`DisplayStretch` is
switched off for the run), then plays `menus.json`'s steps once per entry in `devices` (`key`, then `pad`),
on a freshly booted world each time so a page one device leaves open can't skew the next:

- `{"press": action}` sends the action's first `InputEventKey` (or, for `pad`, its first joypad button or
  stick event; the key when the pad has none) through `Input.parse_input_event`, press then release, as
  device 0 (InputMap copies carry device -1, which built-in actions like `ui_text_submit` don't match);
  `{"key": "Tab"}` sends one raw key for bindings that aren't actions (the map's deliveries key);
- `{"type": text}` sends unicode key events; `{"paste": text}` uses `DisplayServer.clipboard_set` and the
  platform's `ui_paste` key, or — when the headless clipboard keeps nothing — writes the focused field and
  emits `text_changed`, and the log's `press` says which path ran;
- `"only": "key"|"pad"` on a step plays it on that device alone (Esc and B differ in how many presses leave a page);
- `{"call": method, "args": [...]}` calls a `LevelView` method, for pages no press reaches headless (the wreck
  page needs a dead engine, the service menu a stop at a teleport point); an arg `{"teleport": i}` becomes
  `teleport_points()[i]`; `{"wait": frames}` (default 2). A card confirm's flash is skipped
  (`CardCarousel.skip_confirm_flash`) so the next press lands on the page it opened.

There is no title menu any more (`title.tscn` boots straight into the world), so the flow starts in the world.
After each step it logs `page` (`MenuFlow.page_id`: the focused menu's `MenuPage` title plus the nearest script
class, no node paths), `focus` (the focused control's text, a `CardCarousel`'s selected card title, or for a
textless widget its nearby label and class, e.g. `Master (HSlider)`),
`changed` (`MenuFlow.diff` of `Save.profile.settings`, the `LevelView` session statics, `paused` and the map; not `level_pose` / `level_map_seen`, which change on every drive) and
`boxes` (every visible Control under the page, `[text or class, [x, y, w, h]]` in whole logical pixels).
The flow never presses Send link / Sign in, and `Cloud` stays off under `Benchmark.active`, so it never
touches the network.

    $GODOT --headless --fixed-fps 60 res://benchmark/menu_flow.tscn -- --golden --seed=90210 --out=/tmp/m.jsonl

Diff two logs to see which page, `focus` or `boxes` a menu change moved.

## Rust port (`crates/ui`)

`nav.rs` ports `MenuNav` as `Nav::attach` / `Nav::update` (the deferred and re-show grab) / `Nav::handle(Action)` returning an `Outcome` the host acts on (`Back`, `Activated`, `Adjusted`, ...). Focus order is explicit rows (`Opts::order`), not Godot's spatial search. `input_blocked` and the modal carve-out are `nav::input_blocked` over `Tree::modals`. Not ported: a widget that owns its own left/right (`menu_nav_handles_side`, the CardCarousel), which WP15 needs to add.

## Rust pages (`crates/game/src/pages/`)

WP15 ports the Godot pages to `ui::Tree` builders, one file per page: `pause` (card carousel plus the arm/open/resume state machine), `settings` (list, audio, display, camera, schemes, reset), `confirm` (modal popup, `open` refuses a second unless `allow_stack`), `conflict`, `loading` (tips, dots), `title` (boot decision), `rest_stop` (shop cards and back targets), `tuning`, `deliveries`, `wreck`, `garage`, `npc_dialogue` and `npc_lines` (typewriter), `flow` (menu-flow rows). `common.rs` holds `Page`, `Intent` and the shared card/frame builders. Card pages (`common::card_page`) draw like Godot's `CardUI.card_page`: no panel fill (the game shows between the cards), a 60 px header slot, black 220x308 cards with only the selected one opaque (`Node.alpha`, set by `Page::sync_carousel`), and for the pause menu a `PANEL_DIM` backdrop (`CardSpec.backdrop`). `DrawList` multiplies `Node.alpha` down the tree and draws a box's shadow as the two strips poking out from under it (so a faded card has no doubled shadow). `PauseModel::level()` is the level's card set (Map, Garage, Parts, Tune car after Resume). The app shell lays the UI out in a 720 px tall frame (`GameConfig.render_height`), not the 400 px authoring height. Card icons are not drawn yet.

`pages::registry()` lists every page for `ui::nav::verify_pages` (`crates/game/tests/pages.rs`).

Key-binding (Controls) and Dev pages are ported and walked in `crates/game/tests/pages.rs` (`controls_page_walks_rows_and_columns_and_back_leaves`, `dev_page_buttons_are_reachable_in_order_and_back_leaves`). Not ported: control-scheme diagram, card art and previews, carousel scrolling, the scroll safety net. Exact box parity is only checked for the settings list, display and camera text nodes and the pause card columns.

- Rust drive screen: the pause button (top right, `chrome::pause_button`) opens the pause menu on mouse click or touch down (`Shell::pause_button_hit`); Esc and gamepad Start already toggle it.

- `pages/menus.rs` (`Menus`) is the one controller the shell drives: which view is up (pause, settings, garage, tune, the Parts pages, a shop's store) plus a modal popup over it. `Menus::press(Action)` routes to the popup if one is up, else the page, and returns `Effect`s (`ResetToRoad`, `Master`, `Music`, `Camera`, `Wipe...`) for `Shell::apply`. `toggle` is Esc / Start: opens the menu, or acts as Back when it is open. The pointer (`pointer_down/move/up`) focuses the topmost widget under it, jumps sliders, presses a button on release over the same widget, and keeps the carousel drag/tap. The left stick becomes direction presses in `Shell::stick_action`. Deliveries is a view (`set_deliveries` rows, a pick gives `Effect::StartDelivery`); Photo Mode closes the menu and returns `Effect::PhotoMode` (the shell runs the free camera: WASD/stick fly, drag look, wheel zoom, P/West saves a PNG, Esc/Start back). Controls rebinding: a slot press calls `start_capture`, the next device event (`Menus::capture`, Esc cancels) rebinds and returns `Effect::Bindings` (saved as setting `input_bindings`). `caret_visible(secs)` blinks the text caret (`Shell::paint_caret`); `tick_busy`/`busy_visible` drive the cloud cover over account requests.
- Rust pointer hit-testing: `Shell::logical` maps window pixels to UI pixels per axis (the 3D target is `horizontal_stretch` narrower than the window, so x and y scales differ; one shared scale put clicks off in y). `Menus::hit` only searches the topmost page (the popup if up), skips nodes hidden by a `Layer` (`Tree::on_screen`) and nodes scrolled out of a `Scroll` viewport. Test: `a_click_lands_on_the_popup_button_and_never_on_the_page_under_it` in `crates/game/tests/pages.rs`.
- Account page (`pages/settings.rs` `account_page`, `AccountModel`) has two `TextField`s (email, code). `Shell::typed` turns keys into text while a field is being edited (US layout, Shift, Ctrl/Cmd+V paste, Backspace; Enter or Esc end the edit). Buttons queue `account::Cmd`s; `account::drive(menus, game, persist)` runs them against `Persist.cloud` once per frame (`Shell::drive_cloud`), polls the `Op<Out>`s, turns `Event::ConflictDetected` into the conflict popup (`later` / `use_cloud` / `keep_local`) and refreshes the page. Wiping progress calls `Persist::new_game`.
- Tests: `crates/game/tests/pages.rs` `mod menus` (Enter activates, Back unwinds, popup is modal, typing, account requests), `shell.rs` (key / stick mapping).

### Parts pages and the shop store (Rust)

- While cargo is aboard the other Garage cars are greyed (`CarRow.locked`, "On a delivery"); picking one shows `confirm::cant_change_cars` and `fitting::drive` refuses. A car bought meanwhile goes to the garage with the same popup. If a chosen car's files fail to load, `play.rs` `sync_car` puts the choice back to the car still being driven.
- The pause **Parts** row opens `rest_stop.rs`'s Shop / Upgrades / Tires / Drivetrain pages inside `Menus` (`View::Parts`); Back steps a sub-page to the Shop, then to pause (`rest_stop::back_target`). `Shell::sync_parts` feeds `Menus::set_parts` `fitting::garage(game)` (stats header, part rows with catalogue names and blurbs, engine rows) and `set_tune` on every pause open and after each change. A press returns `Effect::TogglePart(i)`, `StockTires`, `FitEngine(id)` or `Tune`; `Shell::apply` runs the matching `game::fitting` call, which edits `Profile.owned` (saved as `level_car`), applies the slot rule and refits the driven car. Store buys go through `store::buy_in_game` (first car bought is driven, a part bought is switched on; tire and kit rows are limited to what the car can take and blocked ones show their reason).
- `MapOut::Shop(i)` calls `Menus::open_store(store::model_for(game, i))`, the `store.rs` page: a card per stock item with its price (`StoreModel`, `StoreRow`; cars only if the catalogue knows them), Owned / Driving tags, a "Buy X for £N?" No/Yes popup (`store::confirm_spec`, default Yes; short of money gives `confirm::cant_afford`). Yes returns `Effect::Buy(row)`; the shell runs `store::buy(&mut game.profile, ..)` (money down, a car pushed to `profile.cars`, a part to `profile.parts[car_id]`, the same shapes `Persist` saves as `level_money` / `level_cars` / `level_parts`), then reopens the page with fresh stock. Back closes the menu. Part names come from the id (`store::part_name`), since the boost labels, blurbs and per-car tire/kit filtering are not ported; a first-ever buy does not start driving the car.
- Tests: `crates/game/tests/pages.rs` (`store_tests`).

## Rally-run screens (December 2026)
The pause menu's Map, Deliveries, Garage, Parts and Tune car rows are gone (`PauseModel::run()`: Resume, Reset to road, Photo Mode, Quit run, Settings; `PauseModel::level()` still holds the old set for the unit tests). Every run screen (main, car pick, car shop, stats, stage cleared, draft, result) is one `pages::run::RunPage` shown by `Menus::open_run` as a `card_page` over an orbiting camera, so keyboard, gamepad and touch navigation come for free; the page is in `pages::registry()` (`run`) for the focus-order check. A press comes back as `Effect::RunKey(key)` (`settings` opens the settings pages, whose Back returns to the run screen via `settings_from_run`); Back on a screen with a `back_key` sends that key, and on the main screen does nothing. Tests: `pages.rs` (`menus::run_screens_send_their_cards_to_the_host_…`, `the_run_pause_menu_quits_the_run`). See [rally-runs.md](rally-runs.md).
