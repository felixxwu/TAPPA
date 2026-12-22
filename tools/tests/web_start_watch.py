"""Checks web_start.sh rebuilds for an edit saved while a build is still running, in a throwaway copy with stub build tools."""
import os, shutil, signal, subprocess, sys, tempfile, time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
BUILD = """#!/bin/sh
cat crates/a.rs >> builds.log
sleep 2
mkdir -p build/viewer && echo '<head></head>' > build/viewer/index.html && touch build/viewer/viewer.js
"""


def wait_for_builds(log, wanted):
    end = time.time() + 20
    while time.time() < end:
        if log.exists() and log.read_text().split() == wanted:
            return
        time.sleep(0.1)
    sys.exit(f"FAIL: wanted builds of {wanted}, got {log.read_text().split() if log.exists() else []}")


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    shutil.copy(REPO / "web_start.sh", root)
    stubs = {f"tools/{n}": "#!/bin/sh\n" for n in ["host_cc.sh", "fetch_viewer_data.sh", "wasm_bindgen.sh", "build_labs.sh"]}
    stubs |= {f".cargo/bin/{n}": "#!/bin/sh\n" for n in ["cargo", "open", "xdg-open"]}
    stubs |= {"tools/build_viewer_web.sh": BUILD, "tools/web_manifest.py": "", "tools/bench_collector.py": "import time\ntime.sleep(60)\n"}
    for name, text in stubs.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(text)
        (root / name).chmod(0o755)
    source, log = root / "crates/a.rs", root / "builds.log"
    source.parent.mkdir()
    source.write_text("first\n")
    run = subprocess.Popen(["bash", "web_start.sh"], cwd=root, env={**os.environ, "HOME": tmp}, stdout=subprocess.DEVNULL, start_new_session=True)
    try:
        wait_for_builds(log, ["first"])
        source.write_text("second\n")
        wait_for_builds(log, ["first", "second"])
        source.write_text("third\n")
        wait_for_builds(log, ["first", "second", "third"])
        time.sleep(6)
        wait_for_builds(log, ["first", "second", "third"])
    finally:
        os.killpg(run.pid, signal.SIGTERM)
        run.wait()
print("ok")
