#!/usr/bin/env python3
"""Pixel diff of the Godot UI captures against the Rust ones (see tools/ui_pixel_check.sh).

Godot: build/visual_diff/ui/godot/step_<n>.png (benchmark/menu_flow.gd with UI_SHOTS). Rust: build/visual_diff/ui/rust/<name>.png (viewer --ui-shot).
Writes build/visual_diff/ui/<name>_cmp.png (godot | rust | diff) and fails when a page is over its budget.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent / "build/visual_diff/ui"
TOLERANCE = 24  # a pixel is "bad" when any channel differs by more than this (of 255)
BAD_BUDGET = 0.02  # fraction of bad pixels allowed
MEAN_BUDGET = 2.0  # mean absolute channel error allowed (of 255)

# Rust page name -> the menu-flow step Godot was on (benchmark/flows/menus.json, key device).
PAGES = {
    "hud": -1,
    "pause_resume": 2,
    "pause_map": 3,
    "pause_garage": 6,
    "garage": 7,
    "pause_parts": 10,
    "pause_tune": 14,
    "tune": 15,
    "pause_reset": 18,
    "pause_photo": 19,
    "pause_settings": 20,
    "settings_list": 21,
    "settings_audio": 22,
    "wreck": 72,
    "settings_display": 27,
    "settings_camera": 32,
    "settings_schemes": 43,
    "rest_shop": 11,
    "settings_controls": 38,
    "settings_dev": "settings_dev",
    "confirm": "confirm",
}
# HUD states posed from benchmark/flows/hud_states.json: Godot saves <name>.png, Rust renders the same name.
for _n in ("cruise", "redline", "reverse", "neutral", "boost", "nitrous", "warm", "hot", "damaged", "flash", "delivery", "wrecked", "route"):
    PAGES["hud_" + _n] = "hud_" + _n
# Pages whose budget is looser until the Rust side draws them fully (name -> (bad fraction, mean error)).
BUDGETS = {
    "hud": (0.007, 0.8),
    "tune": (0.006, 1.0),
    "settings_audio": (0.004, 1.2),
    "wreck": (0.012, 1.0), "settings_schemes": (0.012, 1.6),
    "settings_list": (0.006, 1.4),
    "garage": (0.006, 1.2),
    "pause_resume": (0.005, 1.2),
    "pause_map": (0.006, 1.2),
    "pause_garage": (0.005, 1.2),
    "pause_parts": (0.009, 1.7),
    "pause_tune": (0.009, 1.7),
    "pause_reset": (0.009, 2.2),
    "pause_photo": (0.009, 1.7),
    "pause_settings": (0.011, 1.8),
    "hud_cruise": (0.007, 0.8), "hud_redline": (0.007, 0.8), "hud_reverse": (0.007, 0.8), "hud_neutral": (0.007, 0.8),
    "hud_boost": (0.007, 0.8), "hud_nitrous": (0.007, 0.8), "hud_warm": (0.008, 0.9), "hud_hot": (0.010, 1.0),
    "hud_damaged": (0.007, 0.8), "hud_flash": (0.006, 0.8), "hud_delivery": (0.010, 1.5), "hud_wrecked": (0.011, 1.6), "hud_route": (0.010, 1.5),
    "settings_controls": (0.02, 2.0),
}


def load(path):
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.int16)


def main():
    only = sys.argv[1:]
    failed = []
    print(f"{'page':16} {'bad%':>7} {'mean':>7}  budget")
    for name, step in PAGES.items():
        if only and name not in only:
            continue
        g, r = ROOT / (f"godot/step_{step}.png" if isinstance(step, int) else f"godot/{step}.png"), ROOT / f"rust/{name}.png"
        if not (g.exists() and r.exists()):
            print(f"{name:16} missing {g if not g.exists() else r}")
            failed.append(name)
            continue
        a, b = load(g), load(r)
        if a.shape != b.shape:
            print(f"{name:16} size {a.shape} vs {b.shape}")
            failed.append(name)
            continue
        d = np.abs(a - b)
        bad = float((d.max(axis=2) > TOLERANCE).mean())
        mean = float(d.mean())
        bad_max, mean_max = BUDGETS.get(name, (BAD_BUDGET, MEAN_BUDGET))
        ok = bad <= bad_max and mean <= mean_max
        print(f"{name:16} {bad * 100:7.2f} {mean:7.2f}  {'ok' if ok else f'OVER ({bad_max * 100:.1f}%, {mean_max})'}")
        heat = np.clip(d.max(axis=2) * 4, 0, 255).astype(np.uint8)
        side = np.concatenate([a.astype(np.uint8), b.astype(np.uint8), np.stack([heat] * 3, axis=2)], axis=1)
        Image.fromarray(side).save(ROOT / f"{name}_cmp.png")
        if not ok:
            failed.append(name)
    if failed:
        print("ui_pixels: over budget or missing:", ", ".join(failed))
        return 1
    print("ui_pixels: all ok")
    return 0


sys.exit(main())
