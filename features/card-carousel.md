# Card Carousel

**Source:** `crates/game/src/pages/common.rs` (`card_page`, `CardSpec`, `Entry`, `Page`'s carousel
methods, `Glide`, `carousel_x`), `crates/game/src/pages/menus.rs` (pointer and drag handling:
`pointer_down` / `pointer_move` / `pointer_up`, `glide_tick`, `note_card`), `crates/game/src/pages/run.rs`
(`build`, which picks a card page or a list for a run screen), `crates/render/src/preview.rs`
(`CarPreview`, the car cards' 3D previews).

**Tests:** `crates/game/tests/pages.rs` (`the_selected_card_sits_in_the_middle_after_a_wider_card`,
`a_card_dragged_just_past_the_middle_is_the_one_selected`,
`the_selected_card_sits_mid_screen_in_any_window_width`,
`garage_cards_with_figures_fit_every_window_and_the_selected_one_sits_mid_screen`, `garage_cards_with_figures_are_stepped_opened_and_left_with_the_keys`,
`a_card_with_a_car_shows_a_preview_of_it_and_the_others_keep_their_icon`,
`the_button_under_the_cards_acts_on_the_card_last_looked_at`, `accept_on_the_first_card_resumes_and_closes`,
`run_screens_send_their_cards_to_the_host_and_only_subscreens_have_a_back`, `the_packed_icons_are_the_ones_the_importer_ships`, `every_icon_a_page_names_is_packed`, `every_part_icon_is_packed`).

A horizontal row of big cards, one choice each, with the selected card in the middle of the screen
at full opacity and what the others hold dimmed, on panels that stay solid black. It is how the run screens offer choices: the main screen, the
opponent and car picks, the garage, the upgrade cards, free roam's Change car, and the Wrecked page
(`pages/wreck.rs`). Run screens that set `RunPage::list` (parts, free-roam upgrades, stats, pause and
the like) use `list_page` instead; see [rally-runs.md](rally-runs.md).

## A card

`card_page(tree, &CardSpec)` builds the page in the shared frame ([ui-design-system.md](ui-design-system.md)): the title
and header notes in the top bar, the card row, and `back` and `actions` in the bottom bar. Each `Entry` becomes one panel
`CAROUSEL.card_w` × `CARD_H`, taller by `CAR_ART_H - ART_H` when the page shows cars. The heights are
sized so a full car-picker page fits a short logical frame and clears the corner boxes
(`crates/game/tests/pages.rs` → `the_car_picker_fits_a_short_window_below_the_hud_corner`, which
lays it out at 500×625 and 960×540). A card's height grows when its wrapped title or text needs
more room; the row's anchored height feeds the page column through `Kind::Control`'s min size in
`crates/ui/src/layout.rs`, so the buttons under the cards move down with it instead of overlapping
(`no_menu_elements_overlap_on_any_page` lays out every registered page at 1280×720, 500×625 and
960×540 four times, since wrapped text settles on later layouts):

- **Art:** the icon named by `Entry::icon` (`CARD_ICONS` lists them; `generic` when empty), or, when
  `Entry::car` is set, a spinning 3D preview of that car (`Kind::CarPreview`, with taller art,
  `CAR_ART_H`). `Entry::icon_role` recolours the icon (the rally picker's gold trophy).
- **Title:** the card's button, in capitals at the title font size, wrapping if needed.
- **Lines:** `desc` and `subtitle` (dim, wrapped), `pay` (money colour, wrapped) and `extra` (money colour by default, or
  `Entry::value`'s role).
- With `CardSpec::cards_centred` (the main menu, whose cards have no lines) the icon and title sit in
  the middle of the card as a group; other card pages start at the top.
- `greyed` mutes the title.
- **Full figures:** an entry with `Entry::stats` (the garage's cars) is laid out by `stats_face` instead: a wider card
  (`card_carousel_stats_card_width`, narrow enough for a 500 px frame) with a smaller car preview (`STATS_CAR_PX`, sized so the longest car stays clear of the text as it turns) beside its name, PI, fitted parts and
  engine, and under them one dotted row per figure. The best of the garage in each figure is green (`CardStat::best`).
  Look check: `viewer --ui-shot=garage` (its PI figures are off, as it loads no level).

A card's width is only a minimum: a long unwrapped word makes it wider, so `carousel_x` reads each
card's centre from where layout put it rather than assuming `index × CAROUSEL.step` (that formula is only
the fallback before the first layout).

## Moving between cards

The cards are one navigation row and the buttons under them another (`Nav::attach` with `order`),
so left / right / up / down / enter / back work on keyboard and gamepad like every menu
(`crates/ui/src/nav.rs`). When focus moves to another card, `Menus::press` starts a `Glide`: the row
eases to centre the new card over `CAROUSEL.glide_s` (cubic ease-out), and `Page::set_row_x` fades what each card
holds, not its panel, between `card_carousel_unselected_alpha` and full opacity by how near the centre it is. At rest, `Menus::glide_tick` re-runs
`Page::sync_carousel` every frame, because card widths are only known after layout.

**Pointer and touch** (`Menus::pointer_*`): a press anywhere on the page except another control
starts a drag; past 4 px the row follows the finger. On release, `Page::end_drag` moves on by one card for
each next card the row has gone `card_carousel_drag_step_fraction` of the way to, measured between the cards' real centres,
then glides there. A card pulled slightly past the middle is still the one picked.
With focus on a button under the cards there is no selected card, so the drag is measured from the card nearest the row
(`Page::nearest_card`).
A tap without a drag selects the tapped card, or presses it if it was already selected.

**Buttons under the cards** act on the card last looked at: `Menus::note_card` keeps
`last_card` up to date before focus moves off the row, so the run's "Fit parts" button knows which
car was highlighted.

`CardSpec::under_cards` is a row of buttons centred right under the cards (`under_cards_button`): the
upgrade cards' **Reroll** and **Repair** (`RunPage::under_cards`), each with an icon, a name and a price. They
always sit side by side; where one gets too narrow for a single line the price goes under the name.
On a wide, short frame (`Tree::short`, `ui::layout::is_short`: a phone on its side) there is no room for that row, so
they go in the bottom bar between the leaving buttons and Continue, and the bar has no gap for the song title. Test:
`on_a_phone_on_its_side_the_upgrade_page_keeps_its_bottom_bar_on_screen`; look check `viewer --ui-shot=upgrades --size=1200x540`.

## Upgrade card spin

Newly dealt upgrade cards are revealed like a slot machine (`pages/spin.rs`, `Menus::offer_spin`): each
card's frame stays still while its whole content turns as a vertical reel (`Kind::Reel`, clipped to
the card's inside with a shade top and bottom), past other upgrades the car could have been dealt
(`RunPage::reel`, from `Game::card_pool`), then overshoots slightly and settles. Cards land left to right,
`upgrade_spin_s` for the first and `upgrade_spin_gap_s` more for each next one. No card looks
selected until all have landed, and the landed page is an ordinary card page, opened on the middle card.

- Display only: the cards are already dealt. Fillers are picked by hashing, not from the run's RNG,
  and nothing about the spin is saved or sent to a lobby.
- Once per deal: `RunPage::deal` counts the deals of this session and `Menus` remembers the
  last one it spun, so going back, cancelling the confirm, a purchase, a rebuild or a resumed run show the cards
  landed. A reroll is a new deal, so it spins too.
- A confirm, back, direction press, click, tap or wheel scroll during the spin lands every card and does nothing else.
- Ticks while it turns and a clunk per landing are `Cue`s the shell plays through `Audio::play_beep`
  (`upgrade_spin_tick_*`, `upgrade_spin_clunk_*`), so the sound effect and master settings apply.

## Car previews

`Entry::car(id)` cards draw `Kind::CarPreview`. `render::CarPreview` renders up to `ui::PREVIEW_CELLS`
cars (off-screen cards count, so it must cover the whole catalogue) into one shared texture (`ui::PREVIEW_SHEET`, cells of `DrawList::preview_px`) in one
offscreen pass, only on frames where `DrawList::preview_cells` is non-empty, and the UI shader samples
its cell. The spin and framing come from `card_carousel_car_spin_deg_per_s`,
`card_carousel_car_preview_fov_deg` and `card_carousel_car_preview_frame_margin` in `config/game.toml`
(`Shell` in `crates/app/src/shell.rs`). Until a car's mesh has loaded (`sync_previews` in
`crates/app/src/play.rs`, one car at a time through `viewer::load_car_source`) the card shows the car
icon. The preview is the stock car: owned-car paint and fitted parts are not shown.

## Tunables

Card width, gap, unselected fade, glide time and drag step come from the `card_carousel_*` keys in
`config/game.toml`, read once into `common::CAROUSEL`; the card height `CARD_H` is a constant in `common.rs`. The upgrade
spin's timing and sounds are the `upgrade_spin_*` keys, read into `spin::SPIN`.
