# Menus

The game boots straight into the world (`viewer --play`; on the web `web/game/index.html` calls `run_game`,
unless the query asks for `?replay=1`, `?state=` or `?check=`). Between runs the player is on
the run's main screen (Race, Garage, Multiplayer, Free roam, Stats, Settings, Quit game);
those run screens are described in [rally-runs.md](rally-runs.md). This page covers the menu
machinery they share, the pause menu, popups and text input. The navigation framework is
[menu-navigation.md](menu-navigation.md); modals are [modals.md](modals.md); card lists are
[card-carousel.md](card-carousel.md).

**Sources:** `crates/ui` (the widget tree `Tree`, layout, `nav::Nav`, theme),
`crates/game/src/pages/` (one file per page: `pause.rs`, `settings.rs`, `run.rs`,
`confirm.rs`, `conflict.rs`, `account.rs`, `wreck.rs`, `join_code.rs`, …),
`crates/game/src/pages/menus.rs` (`Menus`: which page is up and what a press does, as
`Effect`s), and `crates/app/src/shell.rs` (`Shell` routes input to `Menus` and paints the tree;
`shell/effects.rs` applies the `Effect`s to the `Game`).

**Tests:** `crates/game/tests/pages.rs` (`every_page_has_a_focus_order_and_a_back_handler`,
`pause_opens_on_resume_and_back_resumes`, `pause_state_machine_steps_through_its_pages`,
`a_popup_is_modal_refuses_a_second_and_back_picks_its_back_action`, …),
`crates/ui/tests/ui.rs` (nav, text field, modal rules), `crates/game/tests/run_level.rs`
(`only_a_menu_over_a_stage_freezes_the_world`,
`behind_a_menu_the_car_stays_braked_and_takes_no_damage`).

## Menus take the input, they don't freeze the world

`Game::hold_for_menu(up)` (`crates/game/src/tick.rs`, called by `Shell::hold`) sets
`menu_up`: the car stands on the brakes and handbrake whatever is pressed and takes no
damage, free look and touch driving are off, the sound plays its menu mix, road recovery
waits, and the shell hides the HUD and gauge cluster. It sets `paused` (no ticks at all) only
when the menu is over a stage or free roam, i.e. the player paused mid-drive; photo mode also
freezes. So snow keeps falling, the parked car idles and the main screen's flyover moves
behind every other menu.

## Button order — leaving is left, proceeding is right

Every page keeps these at the two ends of the bottom bar ([ui-design-system.md](ui-design-system.md), "The shared frame").
**In any row of buttons: the action that LEAVES (Back / Exit / Cancel / Quit / Decide
later) is leftmost, and the action that PROCEEDS (Start / Enter / Confirm / Drive) is
rightmost.** Everything else sits between them. This is a house rule, not a per-screen
choice — apply it to every new row without asking.

**Popup layout** (`pages/confirm.rs`, `ConfirmSpec`): a tagged panel 632 wide with the text, any
before-and-after table as dotted rows, and the button row. A destructive action is red (`Action::danger`).

**Two traps when reordering an existing row:**

1. **`ConfirmSpec::default_index` and `back_index` are positional.** Reversing `actions`
   without updating them silently changes which button is focused and which one Esc /
   gamepad B fires.
2. **Positions are not constants.** A row can have conditional members ("Quit game" only
   where the host can close itself), so compute indices rather than hardcoding them, and have
   tests find buttons by key or text.

**Vertical columns are a separate convention:** they put the exit at the bottom (last): the
account forms and the `< Back` at the foot of every scrolled page.

## Pause menu (`pages/pause.rs`)

A top-right Pause button (two bars, `hud::chrome::paint_pause_button`), Esc or gamepad Start
opens it over a darkened backdrop as a list titled **Paused**, with "Stage n of N" beside the title during a run
(`PauseModel::note`). The list holds **Restart stage** (while this stage's retry is left, with "n left" from `PauseModel::retries`; it asks first with `confirm::restart_stage`, Cancel as default and Back), **Reset to road**, **Map**,
**Car  >** and **Photo Mode**. The bottom bar holds the way out of the run on the left (`pause::leave_entry`) and
**Settings** and the green **Resume** on the right. Below `pause::NARROW_BELOW` wide, Settings is the last row of the
list instead (`Menus::set_width`). Down from the list lands on Resume, not on leaving (`nav::Opts::landing`).
The extras come from `Game::pause_model`: **Quit run** during a run, and Change car / Upgrades
/ Leave free roam in free roam ([rally-runs.md](rally-runs.md)). The **Car** submenu
(`View::PauseCar`, `pause::build_car`) holds **Tune car**, **Change car** and **Upgrades**
in free roam; Back returns to the pause list. During a run only Tune car would be in it, so that row takes its place. An extra row closes the menu and is sent on as
`Effect::RunKey`. **Map** closes the menu and sends `Effect::OpenMap`, raising the full-screen map
([rust-game.md](rust-game.md)).

- Opening always lands the cursor on Resume; coming back from Settings or photo mode puts it
  on the row that left (`Pause::return_card`).
- **Reset to road** closes the menu and sends `Effect::ResetToRoad`; during a stage it goes
  back to the last checkpoint and costs time ([rally-runs.md](rally-runs.md)).
- **Photo Mode** closes the menu and enters the free-fly camera ([camera.md](camera.md)).
- **Settings** shows the settings page ([settings.md](settings.md)); Back steps out of a
  sub-page first, then back to the pause list. A camera or touch-scheme pick applies at once.
- Run pages have their own way in: a gear in the top bar (`Frame::gear` in `common.rs`, on the pages `Screen::has_gear`
  lists), reached with up. Back returns to the same page, card and scroll.
- Esc / Start toggles the menu; B on the list resumes. The menu does nothing until it is
  armed (`Pause::set_armed`) and while a popup is up. It won't open over a wrecked car (the
  wrecked page, `pages/wreck.rs`, has one Respawn card instead).

## Text input

`ui::layout::Kind::TextField` is the only free-text input (the account page's email and
code fields; the multiplayer room code uses its own page with an on-screen QWERTY keypad, `join_code.rs`). Typing coexists
with a menu driven by letter keys like this:

- A text field is focusable like any button. **Accept starts typing** (`Tree::editing`);
  from then on `Shell::typed` sends key and text events to the field (Backspace, Ctrl/Cmd+V
  pastes), so WASD types rather than moves.
- **Esc / Back while typing only stops typing** (`Outcome::StoppedTyping`); a second Back
  leaves the page. **Enter stops typing** too; on a phone the on-screen keyboard can cover
  the button, so the form must still be submittable from there.
- **With touch controls on, a field opens its own page** (`SettingsPage::Text`, `settings::text_page`): the
  field, Cancel and Done in one row at the top of the screen, because a phone's landscape keyboard covers the lower
  half and would hide the field. Done or the keyboard's Enter keeps the text; Cancel or Back brings the old text
  back. Both return to the field on the account page. The keyboard comes from `platform::soft_keyboard`
  ([rust-game.md](rust-game.md)). Look check: `--ui-shot=settings_text`.
- `Shell::paint_caret` draws the blinking caret (`menus::caret_visible`).
- Text longer than its field (a long email, a pasted sign-in link) is cut off at the field's margins. While
  typing it slides left so its end and the caret show; otherwise it shows from its start (`ui::draw::field_text_x`).

Covered by `crates/ui/tests/ui.rs` → `back_on_a_text_field_stops_typing_first_then_leaves` and
`a_text_longer_than_its_field_stays_inside_and_shows_its_end_while_typing`.

## Account page

Settings → Account is the optional cloud-save UI (`settings::account_page` builds it,
`pages/account.rs` → `drive` runs its commands against the cloud and shows the answers). Its
fields and buttons are one column; while a cloud call is in flight it shows "Working..." and
offers no buttons. A status change rebuilds the page but keeps the cursor (also a popup's over it), the scroll and any
typing (`Menus::rebuild_in_place`). See [cloud-save.md](cloud-save.md). The cloud-save conflict prompt
(`pages/conflict.rs`) is a popup over whatever page is up.
