# Menu navigation (keyboard / gamepad)

**Sources:** `crates/ui/src/nav.rs` (`Nav` — the flat-menu framework: `attach`,
`update`, `handle`, `input_blocked`, `focus_grab`, `first_focusable`,
`check_navigable`, `verify_pages`), `crates/game/src/pages/menus.rs` (`Menus`, the one
menu controller the shell drives) and `crates/app/src/shell/keys.rs` (device events → nav
actions).

**Tests:** `crates/ui/tests/ui.rs`; `crates/game/tests/pages.rs`
(`every_page_has_a_focus_order_and_a_back_handler` and `mod menus`); `crates/app/src/shell/keys.rs`
`#[cfg(test)]` (`keys_and_pad_map_to_the_same_actions`, `escape_and_start_toggle_but_enter_does_not`).

Every menu in the game is navigable with **up / down / left / right / enter / back**, on
keyboard *and* controller, alongside mouse / touch. This doc is the framework; the screens
themselves are in [menus.md](menus.md).

> **This is a project rule, not a nicety** (CLAUDE.md): when you ADD a menu or CHANGE an
> existing one, wire its navigation in the SAME piece of work and add or update a nav test.
> Don't ship a menu reachable only by pointer.

The button focused on open is the page's main action, at the right of the bottom bar. `button_page` in `crates/game/src/pages/run.rs` falls back to the first enabled button when the selected one is disabled.

On the upgrade cards left and right move between the cards, down reaches **Reroll** and **Repair** side by side under them (one that can't be pressed is skipped), then Save & quit and Continue, and up goes back the same way to the card it left. Tests: `down_from_any_card_reaches_the_row_under_the_cards_then_the_bottom_bar_and_up_returns_to_that_card`, `the_buttons_under_the_cards_sit_side_by_side_at_every_size`.

## Device events → actions

`shell/keys.rs` `action` maps a device event to a `ui::nav::Action`; the menu keys are fixed
here, not read from the rebindable action table:

| Action | Keyboard | Gamepad |
|--------|----------|---------|
| Up / Down / Left / Right | arrows, W/S/A/D | D-pad (left stick via `Shell::stick_action`, past half deflection) |
| Accept | Enter, keypad Enter, Space | A / Cross (South) |
| Back | Backspace, E | B / Circle (East) |

Esc and gamepad Start are the **toggle** (`is_toggle`): with no menu up they open the
pause menu, with one up `Menus::toggle` acts as Back.

## `Nav`: one regime for every page

Each page is a `ui::Tree` subtree. After building it, the page calls
**`Nav::attach(tree, root, Opts { first, has_back, no_grab, order })`** once:

1. **Focus** — every widget under `root` becomes focusable (`Focus::All`) unless it sets
   `skip_nav`.
2. **Order** — `Opts::order` lists the focusable widgets as rows; up/down move between
   rows (keeping the column where it fits), left/right within a row. When a narrow window stacks a row's
   items (`Kind::Split`), up/down also step through them (`stacked_step`). An empty order
   falls back to one widget per row in tree order. Disabled and hidden widgets are
   skipped.
3. **Grab** — the cursor is seated on `first` (or the first focusable widget) on the next
   `Nav::update`, and again whenever the page goes from hidden to shown. If the focused
   widget has left the rows, focus moves to the first row item.
4. **Back** — with `has_back`, Back is reported as `Outcome::Back`; the page maps it to
   its `back_key` (`Page::intent` in `crates/game/src/pages/common.rs`).
5. **Scroll-follow** — every `Kind::Scroll` under the root gets `follow_focus`, so moving
   onto a row scrolled out of view scrolls it in (`Tree::reveal`), together with the headings, text
   and disabled rows next to it that the cursor cannot rest on. A page that opens with
   its cursor further down opens scrolled to it (`Tree::reveal_due`).

6. **Lists with nothing to select** (the stage results): when up or down has nowhere to go, it scrolls such a list
   by a row, and the cursor stays on the button below it (`scroll_unselectable`).

`Nav::handle(tree, nav, action)` returns an `Outcome` (`Moved`, `Activated`, `Adjusted`,
`StartedTyping`, `StoppedTyping`, `Back`, `Ignored`); the host turns it into an intent.
**On a slider** left/right adjust the value by its step instead of moving focus, landing on the
same stops as the pointer (`nav::slider_stop`); a press past the end is `Ignored`. A page
that is not on screen, or is behind an open modal (`input_blocked`, see
[modals.md](modals.md)), ignores every action.

**Card pages** (`common::card_page`, see [card-carousel.md](card-carousel.md)) put all
cards in one order row, so left/right move between cards and the carousel follows the
focused card (`Page::sync_carousel`); down leaves the row for the buttons under the cards, where there are any, or the bottom bar, and up goes back to the card it left
(`Menus::press`).

**Keys that aren't plain focus moves** are handled by `Menus::press` before `Nav`:
`Menus::step_press` turns left/right on a `Row::Step` list row into `<key>:-` / `<key>:+`.
The row draws a - and a + box for touch and mouse, and a tap on one does the same at once (`Menus::pointer_up`). `Menus::press` then routes the
outcome to the popup if one is up, else the page, and returns `Effect`s for
`Shell::apply`.

> **When you add or change a menu**: build it as a page in `crates/game/src/pages/`,
> attach `Nav` once with an explicit `order`, give it a `back_key` or `has_back`, add it
> to `pages::registry()` so `every_page_has_a_focus_order_and_a_back_handler` walks it
> (`verify_pages` checks every widget is focusable and reachable and Back is reported),
> and add a press test in `crates/game/tests/pages.rs` `mod menus`.

## Text fields

`Kind::TextField` is the only text input (the account page's email and code). Accept on a
field starts typing (`Outcome::StartedTyping`, `tree.editing`); while typing, Back stops
typing and leaves the cursor on the field instead of leaving the page, and Accept ends the
edit (`Menus::press`). `Shell::typed` turns keys into text only while a field is being
edited (US layout, Shift, Ctrl/Cmd+V paste, Backspace), so W/A/S/D type letters there
rather than move the cursor. A held Shift, Ctrl or Cmd counts as let go when the window loses
focus (`Shell::set_away`), as its key-up goes to the other app. `Menus::caret_visible` blinks the caret.

With touch controls on, Accept or a tap on a field opens the text page instead (`Menus::open_text_page`), which starts
out typing. There Accept means Done, Back means Cancel, and an arrow leaves the field for the Cancel and Done
buttons (`Menus::leave_text_field`). Tests: `the_text_page_works_with_a_gamepad_and_outlives_a_cloud_change`,
`done_keeps_the_typed_text_and_cancel_brings_the_old_text_back`.

## Pointer and touch

`Menus::pointer_down` / `pointer_move` / `pointer_up` focus the topmost widget under the
pointer, jump sliders, press a button on release over the same widget, and keep the
carousel drag and tap. A held slider follows the pointer until release (`SliderDrag`), though each
step rebuilds the page. Closing the menu drops whatever was held (`Menus::release_pointer`). In a list, a tap selects a row and a second tap presses it; a drag
scrolls without pressing. `Shell::logical` maps window pixels to UI pixels per axis
(the 3D target can be narrower than the window, so x and y scales differ). `Menus::hit`
only searches the topmost page (the popup if one is up) and skips nodes hidden by a
`Layer` (`Tree::on_screen`) or scrolled out of their `Scroll`. Anything lower than a menu row (the bottom bar's buttons, sliders)
takes touches over a full row's height (`row_high`). `Menus::wheel` scrolls the list in
proportion to the wheel or touchpad movement, so a slow two-finger swipe moves it slowly.

On the drive screen the pause button (top right, `crates/game/src/hud/chrome.rs`
`pause_button`, `Shell::pause_button_hit`) opens the pause menu on click or touch; the
fullscreen button left of it is pointer-only, and keyboard / pad reach fullscreen through
F11 (`play/controls.rs`) and Settings → Display. While driving, left click is gas and right click
brake (`Player::mouse_pedal`, `Shell::pedal_click`).

Menu sounds come from `Menus` itself (`press`, `pointer_down`, `pointer_up`, `slide_to`, `capture`), so a new page gets them
without any code; see [sfx.md](sfx.md).

## Pages and the controller

`Menus` holds which view is up (`View::Pause`, `Settings`, `Wreck`, `Run`) plus one popup
over it. Every rally-run screen is a `pages::run::RunPage` shown by `Menus::open_run`; a
press comes back as `Effect::RunKey(key)`, and the run screen's "settings" key (the main
screen's card, or the gear in the top bar where `RunPage::gear` is set, one step up from the page) opens the
settings pages, whose Back returns to the run screen (`Menus::from_run`) with its card and scroll as they were
(`every_run_page_reaches_settings_with_up_and_back_lands_where_it_left`). While
settings, the tune page or a prompt (a cloud conflict) is up over a run screen, a refresh of that same
screen (`RunPage::id`; any lobby message causes one) only swaps the page underneath; a different run
screen replaces them. That, closing the menu and a raised prompt also end a key rebind or wheel set-up
under way (`Menus::stop_listening`), so the next press is not taken as its answer. See
[rally-runs.md](rally-runs.md).

Two page shapes live in `common.rs`: `card_page` (a carousel, with optional action
buttons under it that act on the card last highlighted) and `list_page` (scrolling rows
over a fixed footer; the pause menu uses it). List rows are `Press`, `Step` or
`Info`; greyed and info rows are skipped by the cursor. A rebuild keeps the focused key
and the scroll, as does changing a value on a settings page (`Menus::refresh`).

Other flows through `Menus`:
- **Photo Mode** closes the menu and returns `Effect::PhotoMode`; the shell runs the
  free camera (WASD / stick fly, drag look, wheel zoom, P / gamepad West saves a PNG, Esc / Start back
  to the pause menu).
- **Key bindings**: a slot press calls `Menus::start_capture`; the next device event
  (`Menus::capture`; Esc cancels, and so does the other device's back or pause button) rebinds and returns `Effect::Bindings`, saved as
  setting `input_bindings` ([controls.md](controls.md)).
- **Account**: buttons queue `account::Cmd`s that `account::drive` runs against the cloud
  once per frame (`Shell::drive_cloud`); a detected conflict becomes the conflict popup
  ([cloud-save.md](cloud-save.md)). `Menus::tick_busy` / `busy_visible` drive the cloud
  cover over account requests.
- **Wrecked**: `wreck.rs` is one Respawn card, and Back also respawns.
