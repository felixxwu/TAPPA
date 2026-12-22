"""Checks car_scan/scan.sh stops at a failed stage instead of previewing an earlier run's body, using stub tools."""
import os, subprocess, sys, tempfile
from pathlib import Path

SCAN = Path(__file__).resolve().parents[1] / "car_scan/scan.sh"
BLENDER = """#!/bin/sh
case "$*" in
  *"/$FAIL.py "*)
    echo "Traceback (most recent call last):"
    case "$*" in *"--python-exit-code 1 --python "*) exit 1;; esac
    exit 0;;
esac
echo ALIGNED DONE
"""
MASK = """#!/bin/sh
[ "$FAIL" != mask ] || exit 1
mkdir -p "$2"
"""


def scan(fail):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        work, blender = root / "work", root / "Contents/MacOS/Blender"
        stubs = {
            blender: BLENDER,
            root / "Contents/Resources/5.0/python/bin/python3.11": "#!/bin/sh\n",
            root / "bin/ffmpeg": "#!/bin/sh\n",
            work / "capture": "#!/bin/sh\n",
            work / "mask": MASK,
            work / "frames/f_0001.jpg": "",
            work / "model.usdz": "",
            work / "body/car_body.glb": "from an earlier run",
        }
        for path, text in stubs.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
            path.chmod(0o755)
        env = {**os.environ, "PATH": f"{root / 'bin'}:{os.environ['PATH']}", "BLENDER": str(blender), "FAIL": fail}
        env.pop("PAINT", None)
        run = subprocess.run(["bash", SCAN, "video.mp4", work, "5.0"], env=env, capture_output=True, text=True)
        return run.returncode, run.stdout + run.stderr


code, output = scan("nothing")
if code != 0 or "preview.png" not in output:
    sys.exit(f"FAIL: a clean run should reach the preview, got exit {code}:\n{output}")
for stage in ["mask", "align", "process", "preview"]:
    code, output = scan(stage)
    if code == 0 or "preview.png" in output:
        sys.exit(f"FAIL: a failed {stage} stage should stop the run, got exit {code}:\n{output}")
print("ok")
