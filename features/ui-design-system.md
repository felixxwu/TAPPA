# UI design system

**Sources:** `crates/ui/src/theme.rs` (palette, sizes, box styles), `crates/ui/src/layout.rs`
(`Tree` and its widget builders), `crates/ui/src/draw.rs` (painting to one quad list),
`crates/ui/src/text.rs` (font metrics and the icon atlas), `fonts/` (Jersey 10).

**Tests:** `crates/ui/tests/ui.rs` (`theme_helpers_follow_the_house_rules`, `box_styles`,
`text_quads_sit_on_whole_pixels`, `a_dimmed_node_fades_its_fill_and_its_shadow_without_stacking_layers`, …)

One place that defines how every menu, panel and button looks, so the UI reads as one
consistent whole instead of a pile of one-off colour literals and font sizes. The look is a
retro arcade / terminal aesthetic.

## The look

- **Pixel-grid font** (Jersey 10), so it stays sharp on the game's low-res frame.
- **Pure-black, sharp-cornered panels**: no rounded corners, no gradients, no blur.
- **Crisp ink text with a hard drop shadow** (`DrawList::shadowed_text`, `SHADOW` offset by
  `SHADOW_OFFSET`).
- A **tight accent palette**: **green** = active / selected / positive, **gold** = money /
  reward, **red** = danger / warning (`theme::Role`, `role_color`).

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
5. **Every opaque button and panel casts a hard down-right shadow** (below).

The HUD and touch controls are not menus but reuse the same palette and shadow
([hud.md](hud.md), [mobile-controls.md](mobile-controls.md)).

## Box styles and the drop shadow

A box is a `theme::BoxStyle`: fill, optional underline, margins, and whether it casts a
shadow. The helpers:

- `panel_box(alpha, pad)`: black panel; `Node::panel_style` defaults to a shadowed one.
- `btn_box` / `default_button_box(focused, disabled)`: the button faces. Focused is
  `SURFACE_HOVER` with a green underline.
- `mark_selected` / `mark_panel_focused`: the selected-row treatment, a green underline (3 px via `px()`) and
  green text, with a 10 px margin.
- `shadowed(box)`: turns the shadow on.

The shadow is hard and zero-blur, offset `shadow_offset()` (5 authored px) down-right in
`CARD_SHADOW_COLOR` (20% black), the CSS equivalent of `box-shadow: 5px 5px 0
rgba(0,0,0,0.2)`. `DrawList::style_box` draws only the L that pokes out from under the
box, so a see-through box never shows a second layer of shadow behind itself.

**An invisible box casts no shadow.** `BoxStyle::casts_shadow` is false when the fill's
alpha is 0. Otherwise a transparent panel would paint its whole offset rect as a large
dark box. A new surface that must stay invisible gets this for free.

A dimmed node (`Node::alpha`, e.g. an unfocused card) fades its fill and its shadow
together.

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

Pages still have to fit narrow frames (400–500 logical px wide, e.g. a tall desktop window or
a split-screen pane). `Node::shrink_w` makes a filled child (or a centred popup container) take
the width on offer instead of its minimum, `Node::max_w` caps a stretched column and centres
it (the list page's `LIST_W`), and long labels set `wrap`. `menu_pages_fit_narrow_windows` and
`runtime_menu_pages_fit_narrow_windows` in `crates/game/tests/pages.rs` lay out every registry
page and every non-carousel run screen (multiplayer, parts, stats, results/roadmap/gift and the
failed/over/victory lists) at 400×640 and 500×625, and the ready panels at 400 and 500 wide, 720 tall, and check nothing leaves the frame.

## The palette is grade-baked

The palette constants are derived, not authored: each has been run through the world's
colour grade (`grade_*` keys in `config/game.toml`, see [rendering.md](rendering.md),
"Colour grade") so menus sit in the same palette as the 3D under them. The UI is drawn
after the post-process (`render::present`, the `ui` callback), so it is not shader-graded;
grading the flat constants once offline gives the same cohesion for free.

**Retuning the grade does not update the UI.** Re-bake and paste the output over the
palette in `theme.rs`:

```
tools/bake_ui_palette.sh        # cargo run -p bake -- --ui-palette
```

`crates/bake/src/ui_palette.rs` holds the authored palette (`AUTHORED`) and grades from
that, so running it twice never double-grades. Pure black stays black, and rendered content
drawn into the UI (car previews) is not a palette entry and stays ungraded.

There are exactly two backdrop dims: `PANEL_DIM` (a menu over a still-legible world, e.g.
pause) and `MODAL_DIM` (a blocking modal; `pages::common` `frame_with` with `dim`). Use one of
those for any new dimmer rather than picking a fresh alpha.

## A page's actions go in one bottom row

Every page built by `pages::common` (`card_page`, `list_page`) ends in a single centred action row
(`Frame::actions`, spaced by `GAP`) below its panel. **Back leads it**, leftmost, and the
page's own actions follow (`back_button`, the `spec.back` / `spec.actions` loop in
`crates/game/src/pages/common.rs`). A row the player cannot take (an unaffordable
purchase) is a disabled button, which navigation steps over
(`crates/ui/src/nav.rs`), never a differently-coloured live row.
Navigation itself: [menu-navigation.md](menu-navigation.md).

The damage report and the ready screen use **action tiles** instead (`common::action_tile`, `TILE_W` x `TILE_H`, 300 x 128 frame px): a shadowed Button whose children are an icon (40 px, from the card icons) above the label at TITLE, which wraps to a second line in a narrow tile, with no subtext. `button_page` sets the row's `max_w` to n x `TILE_W` plus the gaps, so the tiles form a centred group of exactly `TILE_W` each at 1280 px and share the row's width when it is narrower. The leftmost enabled tile is the default (focused on open), as for every button row ([menu-navigation.md](menu-navigation.md)). The whole tile is the hit area, and `ui::layout` places a Button's children inside its margins. Other `button_page` screens (results, roadmap, gift, replay) and `back_button` callers are unchanged.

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

A card names its icon with `Entry::icon` at the call site (`run/game.rs`, `pages/run.rs`,
`pages/wreck.rs`); upgrade cards take it from `parts.json`'s `icon` (the part id when
absent) through `fitting::part_icon`, which gives drivetrain conversions `drive_rwd` /
`drive_awd` / `drive_fwd`. Every name must be in `CARD_ICONS` (`pages/common.rs`), or it
draws blank; `crates/game/tests/pages.rs` (`every_card_icon_file_is_packed`,
`every_part_icon_is_packed`) checks the files and every part's icon. After running the
script, re-import (`cargo run --release -p import --bin import -- --out build/neutral`);
a new icon also needs its line in `assets.json`, copied from its neighbours.
