#!/usr/bin/env bash
# Fetches the Godot 4.6.3 source files the Rust ports are copied from into build/godot_ref/ (read-only reference, not committed).
set -euo pipefail
cd "$(dirname "$0")/.."
TAG=4.6.3-stable
OUT=build/godot_ref
FILES=(
  core/math/random_pcg.h core/math/random_pcg.cpp core/math/math_funcs.h core/math/vector3.h core/math/vector3.cpp
  core/math/basis.h core/math/basis.cpp core/math/quaternion.h core/math/quaternion.cpp core/math/transform_3d.h
  core/math/transform_3d.cpp core/math/color.cpp
  main/main.cpp scene/3d/physics/rigid_body_3d.cpp scene/3d/physics/vehicle_body_3d.cpp scene/3d/physics/vehicle_body_3d.h
  modules/jolt_physics/objects/jolt_body_3d.cpp modules/jolt_physics/shapes/jolt_height_map_shape_3d.cpp
  modules/jolt_physics/spaces/jolt_space_3d.cpp
)
for f in "${FILES[@]}"; do
  mkdir -p "$OUT/$(dirname "$f")"
  curl -fL --retry 3 -sS -o "$OUT/$f" "https://raw.githubusercontent.com/godotengine/godot/$TAG/$f" || { echo "godot_ref: failed on $f" >&2; exit 1; }
done
echo "godot_ref: ${#FILES[@]} files in $OUT"
