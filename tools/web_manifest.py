#!/usr/bin/env python3
"""Writes the web page's preload list: every file the game fetches at start, with its size, so the loading screen knows the total up front.

Usage: web_manifest.py OUT.json VIEWER_DIR NEUTRAL_DIR LEVELS_DIR
Paths in the list are relative to the page ("viewer_bg.wasm", "neutral/...", "levels/..."). Music, import bookkeeping and (for levels) everything but the bake, buildings and json are left out; the game fetches those itself when it needs them.
"""
import json, os, sys

SKIP_SUFFIX = (".import", ".manifest", ".diff", ".res")
SKIP_DIRS = ("music/",)


LEVEL_SUFFIX = (".bake.bin", ".buildings.bin", ".json")


def collect(prefix, root):
    for base, _, names in os.walk(root, followlinks=True):
        for n in sorted(names):
            full = os.path.join(base, n)
            rel = os.path.relpath(full, root).replace(os.sep, "/")
            if n.endswith(SKIP_SUFFIX) or rel.startswith(SKIP_DIRS):
                continue
            if prefix == "levels" and not (n.endswith(LEVEL_SUFFIX) and "/" not in rel):
                continue
            yield {"path": f"{prefix}/{rel}", "size": os.path.getsize(full)}


def build(viewer, neutral, levels):
    files = [{"path": "viewer_bg.wasm", "size": os.path.getsize(os.path.join(viewer, "viewer_bg.wasm"))}]
    files += sorted(collect("neutral", neutral), key=lambda f: f["path"])
    files += sorted(collect("levels", levels), key=lambda f: f["path"])
    return {"files": files}


if __name__ == "__main__":
    if len(sys.argv) != 5:
        sys.exit("usage: web_manifest.py OUT.json VIEWER_DIR NEUTRAL_DIR LEVELS_DIR")
    out, viewer, neutral, levels = sys.argv[1:5]
    m = build(viewer, neutral, levels)
    with open(out, "w") as f:
        json.dump(m, f, separators=(",", ":"))
    print(f"preload list: {len(m['files'])} files, {sum(f['size'] for f in m['files']) / 1048576:.1f} MB")
