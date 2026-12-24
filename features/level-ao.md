# Level ambient occlusion

Cheap fake AO for the level: the world is lit by a flat sky colour plus lamps, so contact shadows are all baked or faked. Strengths and reaches are the `level_ao_*` keys in `config/game.toml`.

**Source:** `crates/level/src/ao.rs` (`Ao`, `Footprint`), `crates/app/src/viewer/load.rs` (`ground_ao`, `spectator_meshes`), `crates/app/src/viewer/layout.rs` (`building_mesh_on`), `crates/render/shaders/terrain.wgsl` (`ao_at`, `tree_ao`), `crates/terrain/src/cover.rs` (`bush_shade`), `crates/terrain/src/lib.rs` (`pack_vertex`), `crates/render/src/params.rs` (`table`), `crates/render/shaders/tree.wgsl`, `cover.wgsl`, `props.wgsl`.

**Tests:** `#[cfg(test)]` in `crates/level/src/ao.rs` (`a_box_darkens_inside_and_fades_to_clear`, the tree stamp) and `crates/terrain/src/cover.rs` (`bush_shade_darkens_only_under_bush_cover`).

## Layer 1: ground

- `Ao` is a map on the road frame's texel grid (the bake's `size` and `frame_n`). `viewer::load::ground_ao` builds it every load (not in the bake, so editing buildings or log piles never rebakes) and uploads it as the RGBA `ground ao` texture: R is the box darkening, G and B the trees. `terrain.wgsl` multiplies the surface colour by `tree_ao` and `ao_at` before lighting.
- Trees: one tree per texel (the wider wins), G = its offset from the texel centre in 4 bits per axis, B = patch radius (fraction of a texel, from tree width × `level_ao_tree_radius_scale`, capped at one texel). `tree_ao` reads the 3×3 texels round each pixel, rebuilds each tree's exact xz and darkens with a radial falloff, darkest at the trunk (`level_ao_tree_ground`, passed to the shader as `P[8].z`). Written by `Ao::stamp_trees`.
- Buildings, farm buildings, shops and log piles: `Ao::stamp_box`, a rotated box that fades out over a reach (`level_ao_building_reach_m`/`level_ao_building_ground`, `level_ao_log_reach_m`/`level_ao_log_ground` in `game.toml`). `game::world::building_footprints` lists them (all but the log piles) from the buildings bin; the minimap and the crowds (`footprint_points`) use the same list. Shops use `Footprint::shop` (their building box); plots are skipped. Overlaps keep the darker value.
- Bushes are too dense to stamp: `pack_vertex` in `crates/terrain/src/lib.rs` multiplies the terrain vertex colour by `cover::bush_shade` under bush cover (strength `Tuning::ao_bush_ground`), faded out by snow.

## Layer 2: objects

- Trees (`tree.wgsl`) and bushes (`cover.wgsl`) darken toward their base by model height; the amount and height are rows 4 and 2 of `params::table` (`level_ao_tree_base*`, `level_ao_bush_base*`). Log piles do the same in `props.wgsl` (`level_ao_log_base*`, passed as the log surface's `mode`).
- Buildings, shops, start lines and crop plots get the darkening in their vertex colours when their mesh is built (`viewer::layout::building_mesh_on`, `level_ao_building_base` over `level_ao_building_base_height_m` above the ground; a farm's buildings each from the terrain under them), so it costs nothing at draw time. Spectators get the same once at load (`spectator_meshes` in `viewer/load.rs`); they move, so they cast no ground AO.
