#!/usr/bin/env bash
# Renders the 512 px Welsh tree sheets the game draws (tools/levels/trees/512/) from tools/tree_lab.html; the game shrinks them
# to the smaller levels itself, and the 256 px originals are left alone. Needs Google Chrome.
set -euo pipefail
chrome=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
tools/build_labs.sh
python3 - "$chrome" <<'PY'
import base64, html, json, os, re, subprocess, sys, urllib.parse
chrome, root = sys.argv[1], os.getcwd()
def dom(query):
    return subprocess.run([chrome, "--headless=new", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
        "--allow-file-access-from-files", "--virtual-time-budget=60000", "--dump-dom",
        f"file://{root}/tools/tree_lab.html?{query}"], capture_output=True, text=True, check=True).stdout
def pre(id, query):
    return html.unescape(re.findall(f'<pre id="{id}">(.*?)</pre>', dom(query), re.S)[-1])
def save(name, url):
    path = f"tools/levels/trees/512/{name}.png"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "wb").write(base64.b64decode(url.split(",", 1)[1]))
    manifest[path] = manifest["tools/levels/trees/birch.png"]
    print(path)
presets = {"sitka_spruce": "Sitka spruce", "young_spruce": "Young spruce (edge)", "birch": "Welsh birch",
    "rowan": "Rowan sapling", "alder": "Alder", "scrub": "Roadside scrub", "snow_laden_spruce": "Snow-laden spruce",
    "snowy_young_spruce": "Snowy young spruce", "dusted_spruce": "Dusted spruce (far)", "snow_bowed_birch": "Snow-bowed birch",
    "alder_snowy": "Snowy alder", "rowan_snowy": "Snowy rowan", "scrub_snowy": "Snowy scrub"}
manifest = json.load(open("assets.json"))
for name, preset in presets.items():
    save(name, pre("atlasOut", urllib.parse.urlencode({"preset": preset, "atlas": 512})))
with open("assets.json", "w") as f:
    f.write("{\n" + ",\n".join(f" {json.dumps(k)}: {json.dumps(v)}" for k, v in sorted(manifest.items())) + "\n}\n")
PY
