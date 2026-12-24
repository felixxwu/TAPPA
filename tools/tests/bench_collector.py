"""Checks the dev server hands out the labs' files but nothing outside their folders, since anyone on the network can ask it, and that it stops with the script that started it."""
import http.client, socket, subprocess, sys, tempfile, time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]


def status(port, path):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    c.request("GET", path)
    return c.getresponse().status


with tempfile.TemporaryDirectory() as web, socket.socket() as s:
    (Path(web) / "index.html").write_text("game")
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    server = subprocess.Popen([sys.executable, REPO / "tools/bench_collector.py", web, str(port), f"{web}/bench", "--stop-with-parent"], stdin=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                status(port, "/")
                break
            except OSError:
                time.sleep(0.05)
        got = {p: status(port, p) for p in ["/", "/tools/tree_lab.html?x=1", "/tools/tree%5Flab.html", "/tools/./tree_lab.html"]}
        assert set(got.values()) == {200}, got
        got = {p: status(port, p) for p in ["/README.md", "/tools/../README.md", "/tools/%2e%2e/README.md", f"/tools/{'../' * 20}etc/hosts"]}
        assert set(got.values()) == {404}, got
        server.stdin.close()
        assert server.wait(timeout=5) == 0
    finally:
        server.kill()
        server.wait()
print("ok")
