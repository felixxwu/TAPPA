#!/usr/bin/env python3
"""Static file server for the web build + a POST sink for benchmark reports.

Used by web_start.sh so the LAN profiling loop is zero-config: the game is served
from here, and a replay benchmark run (?replay=1) POSTs its results JSON back to the SAME origin at
`/bench` (features/benchmark.md -> "Feedback loop"). Each report is written to
the results directory as `<utc-timestamp>-<label>.json` and its headline printed
to the terminal, so Claude can read build/bench-results/*.json and iterate.

    python3 tools/bench_collector.py <web_dir> <port> <results_dir> [cert.pem] [--stop-with-parent]

If a cert file (containing both the certificate and its private key) is given,
the server runs over HTTPS. WebGPU and threaded WebAssembly need a
"secure context", which a plain-HTTP LAN IP is not — so serving the build to a
phone over the LAN requires HTTPS (see web_start.sh).

With --stop-with-parent the server stops when its stdin closes, so a script that
holds the other end of that pipe never leaves it running, however the script ends.
"""
import html
import re
import http.server
import json
import os
import socketserver
import ssl
import sys
import threading
import urllib.parse
from datetime import datetime, timezone
from pathlib import Path

STOP_WITH_PARENT = "--stop-with-parent" in sys.argv
ARGS = [a for a in sys.argv[1:] if a != "--stop-with-parent"]
WEB_DIR, PORT, RESULTS_DIR = ARGS[0], int(ARGS[1]), Path(ARGS[2])
CERT = ARGS[3] if len(ARGS) > 3 else ""

# Reload token for the dev iterate-on-phone loop: the page (export head_include)
# polls GET /reload-token and reloads when it changes. The token embeds this
# server process's start time, so a rebuild (which restarts the server) flips it
# automatically; POST /reload bumps the counter to force a reload without a rebuild.
_START = datetime.now(timezone.utc).strftime("%H%M%S")
_reload_counter = 0


REPO = Path(__file__).resolve().parent.parent
LAB_FILES = ("/tools/", "/build/labs/", "/models/", "/build/neutral/", "/textures/", "/icons/", "/config/catalogue/")


def _lab_page(name: str):
    """/buildings -> /tools/building_lab.html (name or name minus a trailing s)."""
    for n in (name, name.removesuffix("s")):
        if n and (REPO / "tools" / f"{n}_lab.html").is_file():
            return f"/tools/{n}_lab.html"
    return None


def _labs_index() -> bytes:
    """/labs: a page linking every tools/<name>_lab.html by its <title>."""
    rows = []
    for f in sorted((REPO / "tools").glob("*_lab.html")):
        name = f.name.removesuffix("_lab.html")
        m = re.search(r"<title>(.*?)</title>", f.read_text(encoding="utf-8", errors="ignore"), re.S)
        rows.append(f'<li><a href="/tools/{f.name}">{html.escape(m.group(1).strip() if m else name)}</a> <code>/{name}</code></li>')
    return ("<!doctype html><meta charset=utf-8><title>Labs</title>"
            "<style>body{font:15px system-ui;background:#15171a;color:#ddd;padding:24px}a{color:#8cf}code{color:#889;margin-left:8px}li{margin:8px 0}</style>"
            "<h1>Labs</h1><ul>" + "".join(rows) + "</ul>").encode()


def _safe(name: str) -> str:
    return "".join(c if (c.isalnum() or c in "-_.") else "-" for c in name)[:120]


def _headline(report: dict) -> str:
    stats = report.get("stats", {}) or {}
    scripts = report.get("scripts", {}) or {}
    top = ""
    if scripts:
        k = max(scripts, key=lambda x: scripts[x])
        top = f"  top-script {k}={scripts[k]:.2f}ms"
    dev = report.get("device", {}) or {}
    return (
        f"[bench] {report.get('label', '?')}  "
        f"fps {stats.get('fps_avg', 0):.0f} (1% low {stats.get('fps_1pct_low', 0):.0f})  "
        f"frame p99 {stats.get('frame_p99_ms', 0):.1f}ms  "
        f"render cpu {stats.get('render_cpu_ms_avg', 0):.1f} gpu {stats.get('render_gpu_ms_avg', 0):.1f}  "
        f"phys {stats.get('physics_ms_avg', 0):.1f}ms  "
        f"audio-skips {stats.get('audio_skips', 0)}  "
        f"[{dev.get('os', '?')}/{dev.get('model', '?')}]" + top
    )


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **kw):
        super().__init__(*a, directory=WEB_DIR, **kw)

    def translate_path(self, path):
        found = super().translate_path(path)
        url = path.split("?", 1)[0]
        lab = Path(os.path.normpath(REPO / urllib.parse.unquote(url).lstrip("/")))
        if not Path(found).exists() and any(lab.is_relative_to(REPO / d.strip("/")) for d in LAB_FILES):
            return str(lab)
        return found

    def do_GET(self):
        path = self.path.split("?", 1)[0].rstrip("/")
        if path == "/labs":
            body = _labs_index()
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        lab = _lab_page(path.strip("/").removeprefix("lab/")) if path and path.count("/") <= 2 else None
        if lab and not (Path(WEB_DIR) / path.lstrip("/")).exists():
            self.send_response(302)
            self.send_header("Location", lab + ("?" + self.path.split("?", 1)[1] if "?" in self.path else ""))
            self.end_headers()
            return
        if path == "/state.json":
            saved = RESULTS_DIR.parent / "state.json"
            if not saved.exists():
                self.send_error(404)
                return
            body = saved.read_bytes()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if path == "/build-id":
            # web_start.sh rewrites this only once a rebuild is fully exported and patched; the page uses it to retitle its tab.
            stamp = RESULTS_DIR.parent / "web-build-id"
            if not stamp.exists():
                self.send_error(404)
                return
            body = stamp.read_bytes()
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path.rstrip("/") == "/reload-token":
            body = f"{_START}-{_reload_counter}".encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        super().do_GET()

    def do_POST(self):
        global _reload_counter
        if self.path.rstrip("/") == "/reload":
            _reload_counter += 1
            print(f"[reload] token bumped -> {_START}-{_reload_counter}", flush=True)
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"ok":true}')
            return
        if self.path.rstrip("/") == "/state":
            saved = RESULTS_DIR.parent / "state.json"
            saved.parent.mkdir(parents=True, exist_ok=True)
            saved.write_bytes(self.rfile.read(int(self.headers.get("Content-Length", 0))))
            print(f"[state] saved -> {saved}", flush=True)
            self.send_response(200)
            self.end_headers()
            return
        if self.path.rstrip("/") != "/bench":
            self.send_error(404)
            return
        length = int(self.headers.get("Content-Length", 0))
        raw = self.rfile.read(length)
        try:
            report = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError) as e:
            self.send_error(400, f"bad JSON: {e}")
            return
        if not isinstance(report, dict):
            self.send_error(400, "report must be a JSON object")
            return
        RESULTS_DIR.mkdir(parents=True, exist_ok=True)
        stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        label = _safe(str(report.get("label", "run")))
        path = RESULTS_DIR / f"{stamp}-{label}.json"
        path.write_text(json.dumps(report, indent=2))
        print(_headline(report), flush=True)
        print(f"        -> {path}", flush=True)
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"ok":true}')

    def end_headers(self):
        # Discourage the browser from caching a stale build during rapid iteration.
        self.send_header("Cache-Control", "no-store")
        # The web build is threaded, and browsers only allow threads on a cross-origin isolated page.
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        super().end_headers()


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True
    # The default of 5 waiting connections resets the rest, which a page loading many files sees as "Failed to fetch".
    request_queue_size = 128


def _stop_when_stdin_closes():
    sys.stdin.buffer.read()
    os._exit(0)


if STOP_WITH_PARENT:
    threading.Thread(target=_stop_when_stdin_closes, daemon=True).start()

with Server(("0.0.0.0", PORT), Handler) as httpd:
    if CERT:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(CERT)
        # Handshake in each connection's own thread, not in accept(): one client that stalls
        # mid-handshake would otherwise block every other connection.
        httpd.socket = ctx.wrap_socket(httpd.socket, server_side=True, do_handshake_on_connect=False)
    httpd.serve_forever()
