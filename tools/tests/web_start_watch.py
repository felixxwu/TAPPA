"""Checks web_start.sh's rebuild on save and that quitting stops it, in a throwaway copy with stub build tools."""
import os, shutil, signal, subprocess, sys, tempfile, time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
BUILD = """#!/bin/sh
cat crates/a.rs >> builds.log
sleep 2
echo >> finished.log
mkdir -p build/viewer && echo '<head></head>' > build/viewer/index.html && touch build/viewer/viewer.js
"""


# Stands in for the catalogue check, rejecting a row that is good JSON but no sound.
CARGO = """#!/bin/sh
case "$*" in *check_sounds*) ! grep -q '"0.91"' config/catalogue/sounds.json ;; esac
"""


def wait_for_builds(log, wanted):
    end = time.time() + 20
    while time.time() < end:
        if log.exists() and log.read_text().split() == wanted:
            return
        time.sleep(0.1)
    sys.exit(f"FAIL: wanted builds of {wanted}, got {log.read_text().split() if log.exists() else []}")


def wait_until(what, ok):
    end = time.time() + 20
    while time.time() < end:
        if ok():
            return
        time.sleep(0.1)
    sys.exit(f"FAIL: {what}")


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    shutil.copy(REPO / "web_start.sh", root)
    stubs = {f"tools/{n}": "#!/bin/sh\n" for n in ["host_cc.sh", "fetch_viewer_data.sh", "wasm_bindgen.sh", "build_labs.sh"]}
    stubs |= {f".cargo/bin/{n}": "#!/bin/sh\n" for n in ["open", "xdg-open"]}
    stubs |= {".cargo/bin/cargo": CARGO}
    stubs |= {"tools/build_viewer_web.sh": BUILD, "tools/web_manifest.py": "", "tools/bench_collector.py": "import time\ntime.sleep(60)\n"}
    for name, text in stubs.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(text)
        (root / name).chmod(0o755)
    source, log = root / "crates/a.rs", root / "builds.log"
    source.parent.mkdir()
    source.write_text("first\n")
    sounds, stamp = root / "config/catalogue/sounds.json", root / "build/rust-web/web-build-id"
    sounds.parent.mkdir(parents=True)
    sounds.write_text("[]")
    run = subprocess.Popen(["bash", "web_start.sh"], cwd=root, env={**os.environ, "HOME": tmp}, stdout=subprocess.DEVNULL, start_new_session=True)
    try:
        wait_for_builds(log, ["first"])
        source.write_text("second\n")
        wait_for_builds(log, ["first", "second"])
        source.write_text("third\n")
        wait_for_builds(log, ["first", "second", "third"])
        time.sleep(6)
        wait_for_builds(log, ["first", "second", "third"])
        built = lambda: stamp.read_text().strip() not in ("building", "failed", shipped)
        shipped = ""
        wait_until("no new build id after a code change", built)
        shipped = stamp.read_text().strip()
        sounds.write_text("[1]")
        wait_for_builds(log, ["first", "second", "third", "third"])
        wait_until("a sound change should give a new build id, so the game tab reloads", built)
        shipped = stamp.read_text().strip()
        sounds.write_text("[")
        wait_until("bad JSON should fail the build", lambda: stamp.read_text().strip() == "failed")
        wait_for_builds(log, ["first", "second", "third", "third"])
        sounds.write_text("[2]")
        wait_for_builds(log, ["first", "second", "third", "third", "third"])
        wait_until("a fixed catalogue should build again", built)
        sounds.write_text('[{"amp":"0.91"}]')
        wait_until("a row the game can't read should fail the build", lambda: stamp.read_text().strip() == "failed")
        wait_for_builds(log, ["first", "second", "third", "third", "third"])
        sounds.write_text("[3]")
        wait_for_builds(log, ["first", "second", "third", "third", "third", "third"])
        os.killpg(run.pid, signal.SIGINT)
        run.wait(timeout=10)
        done = (root / "finished.log").read_text()
        time.sleep(4)
        if (root / "finished.log").read_text() != done:
            sys.exit("FAIL: a build outlived Ctrl-C")
    finally:
        try:
            os.killpg(run.pid, signal.SIGTERM)
        except OSError:
            pass
        run.wait()
print("ok")
