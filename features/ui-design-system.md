# UI design system

**Sources:** `crates/ui/src/theme.rs` (palette, sizes, box styles), `crates/ui/src/layout.rs`
(`Tree` and its widget builders), `crates/ui/src/draw.rs` (painting to one quad list),
`crates/ui/src/text.rs` (font metrics and the icon atlas), `fonts/` (Jersey 10).

**Tests:** `crates/ui/tests/ui.rs` (`theme_helpers_follow_the_house_rules`,
`text_quads_sit_on_whole_pixels`, …)

One place that defines how every menu, panel and button looks, so the UI reads as one
consistent whole instead of a pile of one-off colour literals and font sizes. The look is a
retro arcade / terminal aesthetic.

## The look

Every menu looks like part of one measuring instrument:

- **Pixel-grid font** (Jersey 10), so it stays sharp on the game's low-res frame.
- **Pure-black, sharp-cornered boxes with a thin outline** (`LINE`, `LINE_W`) and no corner marks.
  No rounded corners, gradients or drop shadows. The glow comes from the bloom ([rendering.md](rendering.md)).
- **Light tags** (`Kind::Tag`): a panel's name in black on a light strip.
- **Patterns, not solid slabs**: checkers, hatches and dotted lines. Each is a mode of `ui.wgsl`, so a pattern
  costs one quad however many dots it has, and the whole UI stays one draw call.
- A **tight accent palette**: **green** = active / selected / positive, **gold** = money / reward,
  **red** = danger / warning (`theme::Role`, `role_color`).

## House rules

The widget builders on `Tree` bake these in, so a page gets them by using them:

1. **All menu text is UPPERCASE.** `Tree::label`, `title` and `button` run their text
   through `theme::caps`. (`row_button` keeps its text as given.)
2. **One font size everywhere**, `theme::FONT_SIZE` (multiplier `theme::BODY`). The one
   exception is **titles**: `Tree::title` and card names draw at `theme::TITLE`, i.e.
   `TITLE_FONT_SIZE` = 2 × `FONT_SIZE`. Never any other size (see "Fonts" below).
3. **Single-line menu buttons are a fixed height and minimum width** (`Tree::button`:
   `MENU_ROW_H`, `BUTTON_MIN_W`).
4. **Menu backgrounds are pure black**, buttons and panels alike (`theme::BLACK`,
   `panel_box`). Argue any exception here rather than adding it quietly.
5. **One selected style everywhere** (below).
6. **Text is centred by its visible letters**, not by the font's line height: use `DrawList::text_in` or
   `FontMetrics::centred_y` for text in a box.

The HUD and touch controls are not menus but reuse the same palette and boxes
([hud.md](hud.md), [mobile-controls.md](mobile-controls.md)).

## Box styles

A box is a `theme::BoxStyle`: fill, `outline`, a coloured left `edge`,
`underline` and margins. The helpers:

- `panel_box(alpha, pad)`: black panel with an outline.
- `btn_box` / `default_button_box(focused, disabled)`: the button faces.
- `mark_selected` / `mark_panel_focused`: the selected look.

**Selected** is one look for buttons, rows and cards. Setting `underline` gives all of it: a green tint and a green
underline with a light running along it (`DrawList::time`), all inside the box. The buttons in a bottom bar all look
the same until selected; the main one (`Entry::main`) only decides where the cursor lands.

A dimmed node (`Node::alpha`, e.g. an unfocused card) fades all of its box together.

## UI scale

The UI was authored against a 400-tall canvas; the frame is `render_height` (720) tall.
`theme::UI_SCALE` (720 / 400) re-inflates the authored sizes: every design constant
(`FONT_SIZE`, `MENU_ROW_H`, `BUTTON_MIN_W`, `PANEL_PAD`, `GAP`, …) is
`authored × UI_SCALE`, and any other UI pixel size goes through `theme::px(authored)`.

**A box pinned in pixels must be scaled like the text inside it.** A container sized by a
literal (a body width, a `min`) while its text grows with `UI_SCALE` clips or wraps. Pin
sizes through `px`, and test the relation ("the string still fits on one line"), never
either number.

The window draws the UI frame at a whole number of device pixels per UI pixel
(`ui::stretch::device_scale`, `pixel_frame`), so every glyph pixel covers the same number of
screen pixels.

Pages have to fit narrow frames: an upright phone, a tall desktop window or a split-screen pane.
`Node::shrink_w` makes a filled child (or a centred popup container) take the width on offer
instead of its minimum, `Node::max_w` caps a stretched column and centres it, and long labels set
`wrap`. An upright screen is never narrower than 360 UI pixels (`pixel_frame` drops a device
scale step if it has to).

Under `ui::layout::NARROW_BELOW` wide, `Menus::set_size` sets `Tree::narrow`, which builders
read to lay the page out differently (wide layouts are untouched by it):

| Piece | Narrow layout |
|---|---|
| Bar with two or more buttons (`Frame::actions`) | the buttons share the width equally |
| Pause (`ListSpec::stack_footer`) | Resume over the way out, both full width; the song title sits above the rows |
| Sliders with end labels | the labels go under the track |
| Join code keypad | the alphabet in rows of seven |
| Email and code entry | the field on its own line, buttons under it |
| Key bindings | the name over its two buttons |
| Car picker (`RunPage::narrow_heading`) | short title, the rival in the header note |
| Boss card (`intro::paint`) | the two cars stacked |

`menu_pages_fit_narrow_windows` and `runtime_menu_pages_fit_narrow_windows` in
`crates/game/tests/pages.rs` lay out every registry page and every non-carousel run screen at
360×800, 400×640 and 500×625 and check nothing leaves the frame; `crates/game/tests/portrait.rs`
pins the layouts above. Render any page as a phone sees it with
`viewer --ui-shot=<name|all> --size=360x800` (`drive_*` shows the HUD with touch controls).

## The palette

The colours are the `ui_color_*` values in `config/game.toml`, as `[red, green, blue, opacity]`.
`crates/ui/build.rs` turns each into a constant in `theme.rs` (`ui_color_panel_dim` becomes
`theme::PANEL_DIM`), so a new key is a new constant, and a change needs a rebuild. `BLACK` stays
in code, and so do the dial's and map's own colours (`crates/game/src/hud/dial.rs`, `map.rs`).

The UI is drawn after the post-process (`render::present`, the `ui` callback), so the world's
colour grade does not touch it: values are drawn as written. They were picked to sit with the
graded world, so after retuning `grade_*` adjust them by eye.

There are exactly two backdrop dims: `PANEL_DIM` (every menu page over the world except the ready screen, which shows the car on the road) and `MODAL_DIM` (behind a popup).
Use one of those for any new dimmer rather than picking a fresh alpha.

**The world behind a menu is also softly blurred.** `Shell::softens_world` sets `Present::soft`: the frame is blurred
from 13 spread-out points into a half-size texture (`fs_soft` in `bloom.wgsl`), which costs one pass and one draw while a
menu is up ([rendering.md](rendering.md), "Bloom"). The ready screen, the finish screen and the replay show the world clear, and the wrecked page only darkens it. With `bloom_strength = 0` there is
only the darkening. The cost on a phone has not been measured.

## The shared frame

`pages::common::frame` builds every menu page, so they all have the same parts:

- **Top bar** (`TOP_BAR_H`): the title on the left with short notes after it. The money and fullscreen boxes sit centred
  in it on the right (`hud::chrome::menu_corner`), under any popup, which also blocks them; the notes keep clear of them (`Tree::corner`).
- **Slider** (`slider_row`): the words at its ends and its value have set widths, so every slider on a page lines up. A slider with a
  middle fills outwards from it in whole blocks (`DrawList::slider`).
- **Strip** (`Kind::Strip`, `STRIP_H`): the run's stages as numbered blocks, on the screens between stages.
  Lap races can be outlined in red and labelled "RACE" (`DrawList::strip_with_races`). The current stage's moving sweep shows behind its number; only filled blocks put a black plate there.
  `next_icon` marks the first unfilled block (the upgrade page's next weather).
- **Content** in tagged panels (`tagged_panel`) or rows (`Rows`, `scroll_list`).
- **Bottom bar** (`BOTTOM_BAR_H`): `< Back` and anything else that leaves on the left, the way on at the far right.
  A greyed button is skipped by navigation.

The finish screen and the replay leave the bottom bar out: only their buttons stand at the bottom right, over the clear world.

The screens between stages (`roadmap`, `ready`, `finish`, `results`, `gift`) paint their panels themselves into
`Page::area` through `RunPage::paint`, with the helpers in `pages/panels.rs`. Columns stack below
`panels::THREE_COLUMNS_MIN_W`. Navigation: [menu-navigation.md](menu-navigation.md).

## Fonts

`fonts/Jersey10.ttf` is the UI face, a pixel-grid font under the SIL Open Font License
(`fonts/Jersey10-OFL.txt`), made to be read unscaled at low pixel densities.

Crisp rendering needs more than the face: `crates/import/src/font.rs` rasterises it 1-bit
(no antialiasing) at exactly the two sizes the game draws, `SIZES` = 18 and 36 px
(`FONT_SIZE` and `TITLE_FONT_SIZE`), and `DrawList::text` places glyphs on whole pixels.

**The size matters, not just the face.** Jersey 10 only rasterises clean at some sizes; off
them, strokes that should match come out 1 px apart. `tools/render_font_sizes.py` sweeps a
size range with the same hard-threshold rendering, which is how 18 px was picked. If
`UI_SCALE` or `render_height` is retuned, re-run the sweep and re-pick, and keep the
importer's `SIZES` in step with `theme.rs` (`theme_helpers_follow_the_house_rules` checks
`FONT_SIZE` is a multiple of 18).

## Pixel-art icons

Every menu icon is 1-bit pixel art: the card icons in `icons/cards/` (20×20). The HUD's
pause and fullscreen buttons draw their glyphs in code (`hud/chrome.rs`). The icons are
authored as ASCII grids in `tools/build_pixel_icons.py`: edit a grid there and re-run it
(`python3 tools/build_pixel_icons.py [sheet.png]`; the optional path writes a review
sheet). Never hand-edit the PNGs.

**Rules, for every new icon:**

- **Each texel is pure white or fully clear.** Colour comes from a draw-time tint. The game
  keeps only the alpha (`crates/app/src/shell.rs` loads each icon into the font atlas with
  `FontMetrics::add_icon`), and shipped alpha is lossless.
- **Drawn at a whole-number scale on whole pixels.** `DrawList::icon` picks the largest
  integer scale that fits its rect and rounds the top-left to a whole pixel.
- One-pixel strokes and square corners, so the line weight matches Jersey 10's.
- Pick the picture for the choice the player is making: Race is a chequered flag, Garage a
  roller-door garage, Repair a spanner.

A card names its icon with `Entry::icon` at the call site (`run/game/run_pages.rs`, `pages/run.rs`,
`pages/wreck.rs`); upgrade cards take it from `parts.json`'s `icon` (the part id when
absent) through `fitting::part_icon`, which gives drivetrain conversions `drive_rwd` /
`drive_awd` / `drive_fwd`. Every name must be in `CARD_ICONS` (`pages/common.rs`), or it
draws blank; `crates/game/tests/pages.rs` checks that every icon named in the game's code
(`every_icon_a_page_names_is_packed`) and every part's icon (`every_part_icon_is_packed`) is there, and that
the list matches `assets.json` (`the_packed_icons_are_the_ones_the_importer_ships`). `rest_stop` and `shop`
are in neither: only the level editor draws them, straight from the PNGs. After running the
script, re-import (`cargo run --release -p import --bin import -- --out build/neutral`);
a new game icon also needs its line in `assets.json`, copied from its neighbours.
