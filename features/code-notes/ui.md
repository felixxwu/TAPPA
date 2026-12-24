# Code notes: `crates/ui`

What the code itself does not say: meanings of values, reasons and constraints, by file and symbol. Moved out of code comments (see CLAUDE.md, "Comments"); keep each note next to its symbol's file when the code moves.

## `crates/ui/src/draw.rs`

- `Quad`: One screen rectangle: `rect` is x, y, w, h in logical pixels; `uv` is x, y, w, h in glyph-atlas texels, or `uv[0] < 0 (solid; <= -2 draws the image, `uv[1]` texels per pixel; <= -3 the portrait; <= -4 a cell of the car preview strip, whose corner in texels is `uv[1]`, `uv[3]`)` for a solid fill.
- `PREVIEW_PX`: Side in pixels of one car picture on the preview sheet, unless the page sets `preview_px`.
- `PREVIEW_SHEET`: Size of the one texture every car picture shares, filled in rows.
- `preview_px`: Side of this frame's pictures. A page with few cars raises it so they are rendered at the size they are shown instead of being enlarged; set it before the frame's first car, as all cells share it.
- `preview_cells`: The cars `Kind::CarPreview` nodes asked for this frame, in paint order; each one's index is its cell in the strip.
- `preview_ready`: The cars whose picture is already in the strip; the host sets it before painting. Others show the `car` icon.
- `image`: The picture given to `UiPass::set_image`, one texel per pixel from its top-left corner at `r`.
- `image_scaled`: The same picture with `scale` texels per pixel.
- `image_view`: Part of the picture: `scale` texels per pixel, starting at texel `from` at `r`'s top-left (texels past the edge repeat it).
- `car_preview_big`: Car `id`'s spinning picture, `k` times its size (nearest pixel), centred on `c`; nothing while it isn't ready.
- `car_preview`: Car `id`'s spinning picture centred in `r`, or the `car` icon while it is not ready or the strip is full.
- `disc`: A filled circle as one-pixel rows (no anti-aliasing).
- `triangle`: A filled triangle as one-pixel rows (no anti-aliasing).
- `text`: Glyphs are placed on whole logical pixels, which are whole device pixels when the frame is drawn at an integer scale.
- `field_text_x`: Where a text field's text starts; left of the field when typing has outgrown it. The caret is placed from it too.
- `style_box`: The underline is what marks a box as selected, so the tint and the moving light are drawn from it.

## `crates/ui/src/layout.rs`

- `inset`: A 1-bit pixel-art icon from `FontMetrics::add_icon`, drawn at the largest whole-number scale that fits.
- `inset`: A spinning 3D car drawn into the slot; `DrawList` falls back to the `car` icon until that car's picture is ready.
- `bleed_backdrops`: After a menu root is laid out inside the safe area, stretches its full-anchored `ColorRect` children (the dim backdrops) to the whole screen so the notch/home-bar strips are dimmed too; content stays inside the safe area. Called per menu root in `Shell` (`crates/app/src/shell.rs`).
- `alpha`: Opacity of this node and everything under it (a dimmed card).
- `box_name`: How `boxes` names a node: the text for a label or button, else a container class name (`VBoxContainer`, `LineEdit`, …). The names are kept from the Godot menu-flow traces so pinned box lists (`map_action_row_lays_out_to_the_pinned_boxes`) still compare.
- `button_lines`: A button's text broken to fit between its margins; `min_size` and `draw::paint` both use it, so a wrapped button is drawn on as many lines as it was sized for.
- `Tree`: Every node of the UI, pages and modals alike, plus what the viewport owns: the focused node and whether it is being typed into.
- `button`: A menu button: uppercased, the fixed row height and minimum width, not yet focusable until a nav attaches.
- `modal_open`: Modals that are up (not freed, not hidden), the oldest first.
- `is_text_editing`: Is the player typing into a text field right now? A field the cursor merely rests on does not count.
- `control_visible`: Visible by the control chain only: a hidden `Layer` above it does not count.
- `on_screen`: Visible by every ancestor, layers included: actually on screen.
- `boxes`: Every visible node under `root` as `(name, rect)`, in tree order; tests pin layouts with it.
- `fit`: Fill or shrink-and-align the child inside `r`, never below its minimum size.
- `settle`: Wrapped text only knows its height once its width is set, so `layout` runs a few more passes when the page's size has changed.
- `place_box`: Lays out a `VBox` / `HBox`: minimums first, the leftover shared among expanding children by ratio (children that would end below their minimum keep it). A child's `max_w` no longer caps it inside an `HBox` or `VBox`: put the cap on the parent, which sizes the row (the damage report's two cards do this).
- `reveal_due`: The cursor was just seated on a page, so the next `layout` of that page scrolls it into view (rows have no position before then). Restoring a kept scroll clears it.
- `WRAP_SETTLE_PASSES`: Wrapped text takes its height from the width of the layout before, so row positions are only final after a few passes.
- `reveal`: Scrolls the following `Scroll` ancestors just far enough to show `id` and its `surroundings`; laying out again is the caller's job. When they do not all fit, `id` itself comes first, then what is above it.
- `surroundings`: How far up and down from a row there is nothing else the cursor can rest on: its panel's edge, a heading, a disabled row. Only the cursor scrolls the page on keys or a pad, so these are shown along with the row next to them.
- `SCROLLBAR_W`: Width of the vertical scrollbar a `Scroll` reserves when its content is taller than it.

## `crates/ui/src/nav.rs`

- `Action`: What a press means to a menu; arrows, WASD, D-pad and stick are all the same four directions.
- `first`: Where the cursor lands on open; the first focusable widget when it is missing or cannot take focus.
- `has_back`: The page has a Back handler: Back is consumed and reported, not left to the host.
- `no_grab`: `false` for a page rebuilt while parked out of sight, so it does not pull the cursor off the page on screen.
- `order`: Focus rows, top to bottom, each left to right. Empty means one column in tree order.
- `attach`: Makes `root`'s buttons, sliders and fields focusable (unless `skip_nav`), turns on scroll follow, and queues the opening grab. Attaching twice to one root reconfigures the same nav.
- `update`: Once per frame: carries out the opening grab, and re-grabs when the page is shown again.
- `adjust`: Left/right on a slider change its value (one step, or a twentieth of its range) instead of moving the cursor. At the end of the slider it reports `Ignored`, because every `Adjusted` saves the profile and a tune slider also refits the car.
- `slider_stop`: The stop nearest `v`. Keyboard, pad and pointer all land on these stops. They are counted from the slider's ends, not added up step by step, so the middle of a two-way slider is exactly 0.
- `scroll_unselectable`: Lets a keyboard or pad read a list of plain rows that is longer than the screen.
- `focus_grab`: Gives `id` the cursor if it is in the control chain and can take focus, and has the next layout scroll it into view. A hidden layer above it does not stop this.
- `input_blocked`: Should `node` ignore menu input right now: a modal is up and `node` is outside it, or the player is typing. A node inside the open modal is never blocked by it, so the modal keeps its own Back and cursor.
- `check_navigable`: Every focusable widget under `root` can be reached from the opening cursor with direction presses alone, and a page with a Back handler reports it. Returns what is wrong, empty when the page is navigable.
- `PageDef`: A page in the registry: how to build it into a tree and attach its nav; the root it returns has the nav on it.
- `verify_pages`: Builds every page and lists what is wrong with each one's navigation.

## `crates/ui/src/stretch.rs`

- `safe_insets`: Window pixels of the safe area (x, y, w, h) to (start, end) insets in logical pixels: left/top and right/bottom.
- `safe_shift`: How far an edge anchored at `anchor` (0 = start side, 1 = end side) moves for the given insets.
- `frame_stretch`: How much a frame is stretched when it is shown in a screen: its x scale over its y scale (1 when shown unstretched).
- `mirror_inset`: The rear-view inset in a frame: centred, `width_frac` of the width, `aspect` wide in the frame's own pixels, `top_frac` down. The renderer draws it and the HUD clears its labels below it.
- `device_scale`: Whole device pixels per UI pixel for a window `height` px tall: the integer nearest the design height, never below 1, so every glyph pixel covers the same number of device pixels.
- `pixel_frame`: The UI frame for a window drawn at an integer scale: (laid-out size in UI px, size the shader maps to the window exactly, scale). The shader size may be fractional, so a UI pixel is always exactly `scale` device pixels.

## `crates/ui/src/text.rs`

- `Atlas`: The 18 px and 36 px glyph atlases (stacked) plus icons, one coverage byte per pixel.
- `add_icon`: Appends an icon's alpha (`w` x `h`, one byte per pixel) under the glyph atlas so it draws from the same texture; call before the atlas is uploaded.
- `icon`: An icon's x, y, w, h in atlas texels.
- `glyph`: The glyph row for `c` at `mult` and the scale to draw it at: the rasterised 36 px glyph for even multiples (scaled beyond 2x), else the 18 px one scaled.
- `wrap`: Lines of `text` broken at spaces so none is wider than `wrap_width` (a single long word keeps its own line); `\n` breaks too.

## `crates/ui/src/theme.rs`

- `LINE_SPACING`: Extra gap between the lines of a wrapped label.
- `px`: Authored (400 px design height) pixels to this build's pixels.
- `BODY`: The game's one text size is 18 px; text is drawn at a whole multiple of it, so a size is a multiplier (1 body, 2 title).
- `BoxStyle`: A flat box: a fill, an optional bottom underline, content margins (left, top, right, bottom), and an outline.
- `mark_selected`: The look of a menu row: green underline and text when selected, pure black when idle.
- `default_button_box`: The box a button gets in each state when the page didn't style it.
