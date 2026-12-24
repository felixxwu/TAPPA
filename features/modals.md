# Modals and confirms

**Sources:** `crates/game/src/pages/confirm.rs` (the shared confirm popup),
`crates/ui/src/layout.rs` (`Tree::modals`, `Tree::modal_open`), `crates/ui/src/nav.rs`
(`input_blocked`), `crates/game/src/pages/menus.rs` (`Menus::popup`, the popup over any
page), `crates/game/src/pages/common.rs` (`list_page`, the scrolled-body / pinned-footer
page shape).

**Tests:** `crates/game/tests/pages.rs`
(`a_popup_is_modal_refuses_a_second_and_back_picks_its_back_action`,
`a_disabled_default_falls_to_the_first_enabled_button`,
`answering_a_popup_puts_the_cursor_and_scroll_back_where_they_were`), `crates/ui/tests/ui.rs`
(`a_page_behind_a_modal_is_deaf_and_the_modal_is_not`,
`back_on_a_text_field_stops_typing_first_then_leaves`).

Anything that takes over the screen and must be dismissed before the player can carry on.
A modal is also a menu, so it must be keyboard + gamepad navigable, see
[menu-navigation.md](menu-navigation.md).

## The confirm popup (`confirm.rs`)

A full-screen dim backdrop (`theme::MODAL_DIM`) and a centred house panel with a title,
a wrapped body, an optional before → after stat table (`ConfirmSpec::stats`, green when
better, red when worse) and one button per action. `ConfirmSpec` holds:

- `actions`: `Action { label, key, disabled }`; disabled buttons are greyed and skipped
  by the cursor. Pressing a button reports its `key`.
- `default_index`: the button focused on open; if it is disabled, the first enabled one.
- `back_index`: the action Back / cancel picks. Most prompts put the leaving action leftmost
  (0); the wheel-step and FFB-failed prompts pass 1. A negative index also means 0.

`confirm::build` puts the popup in its own `Kind::Layer` root, registers it in
`Tree::modals` and attaches a `Nav` to it. `confirm::dismiss` takes it out of
`Tree::modals` and frees it.

Live popups: the cloud-save conflict (`crates/game/src/pages/conflict.rs`), account
delete / wipe-failed (`crates/game/src/pages/account.rs`), "Wipe all progress?"
(`confirm::wipe_progress`), the "Not available yet" notice (`menus.rs` `notice`), and the
run's take-part / buy / multiplayer-error prompts (`RunPage::confirm`, built in
`crates/game/src/world_systems/run/game.rs` and `run/game/mp_menu.rs`).

The body does not scroll: popups are full-screen and their bodies short, so the panel
(`PANEL_WIDTH` wide) hugs the text. Keep bodies short.

### One modal at a time

`confirm::open(tree, spec, allow_stack)` refuses (returns `None`) while
`Tree::modal_open()` reports one on screen, unless `allow_stack` is set; callers must not
assume a popup came back. There is no queue: re-showing a modal the player has moved
past invents an ordering nobody asked for. `modal_open` skips popups already being freed,
so a popup's own dismissal never blocks its replacement.

The menus hold at most one popup in `Menus::popup`; `Menus::open_popup` replaces it, and
`Menus::show` rebuilds it over whichever page is up. A popup the game brings up by itself (the
cloud conflict, force feedback failed) goes through `Menus::raise_popup`, which opens the pause
menu only if no page is up, so answering it returns to the page underneath. A key pressed on the popup goes to
`Menus::popup_key`, which closes it first and then acts. Answering a popup puts the page's cursor and scroll back
where they were when it opened (`Menus::answer_popup`).

**Commit after you have the screen.** Because `open` can refuse, an irreversible change
must never run before the popup that reports it: open the popup first, and mutate only
once it is there (or in response to its button).

### `input_blocked` — the one "am I deaf right now?" question

`ui::nav::input_blocked(tree, node)` answers whether a page should ignore menu input:
true when a modal is open and `node` is outside it, or when the player is typing in a
text field. The modal's own subtree is never blocked, otherwise the player would be
trapped in a popup that answers nothing. `Nav::handle` applies it to every attached page,
so a page behind a modal neither moves its cursor nor fires Back.

## Page shape — scrolled body, pinned exit

**Every menu page must scroll its content and keep its exit control outside the
scroll.** The logical canvas has a fixed height (`ui::stretch`) while the width follows
the device, so wrapped labels get taller on a narrow phone; a column whose Back button
sits after the content would be pushed off screen by a long string. `menu_back` is
Escape or gamepad B only, so a pushed-off Back on a touch screen traps the player.

`list_page` (`common.rs`) is the builder: rows go in a `Kind::Scroll` with
`follow_focus` on (walking the cursor down scrolls the row into view), and the footer
buttons (`ListSpec::footer`) sit in a bar below it, outside the scroll. The settings
pages (`crates/game/src/pages/settings.rs` `build`) follow the same shape: a scrolled
body with the "< Back" button pinned underneath. Nav order (`Opts::order`) runs from the
body rows into the footer, so down off the last row lands on the exit.

The in-run HUD is not a menu page and must not take this shape: it lets taps through to
the touch controls ([hud.md](hud.md)).
