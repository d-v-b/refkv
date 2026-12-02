"""tools/examples.py: what an example that does not run is put down to."""

import os
import threading
import time
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import override

import examples
import paths
import pytest

SCRIPT = '''# /// script
# dependencies = ["refkv[zarr,images]>=0.2.0", "matplotlib"]
# ///
"""Of https://prose.test/x."""
BASE = "https://a.test/d/"
url = f"https://b.test/{BASE}"
print("no url: https://c.test/", "ftp://d.test/", "https://e.test/ (CC BY 4.0)", "https://f.test")
other = f"https://data.{BASE}.test/x"


def f():
    "Of https://prose.test/y."
'''


@pytest.fixture
def server() -> Iterator[str]:
    """A server that answers a path with the status it names, and closes the connection on /drop."""

    class Handler(BaseHTTPRequestHandler):
        @override
        def log_message(self, format: str, *args: object) -> None:
            pass

        def do_GET(self) -> None:
            if self.path == "/drop":
                self.close_connection = True
                return
            self.send_response(int(self.path[1:]))
            self.send_header("Content-Length", "0")
            self.end_headers()

    s = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    yield f"http://127.0.0.1:{s.server_address[1]}"
    s.shutdown()


def test_urls():
    """Those of a script's code that are a host and a path, not its docstrings' or a part of one; and one at
    least of each example that reads public data, whose prose names its server."""
    assert examples.urls(SCRIPT) == ["https://a.test/d/", "https://b.test/"]
    for docs in paths.each("docs").values():
        if (docs / "example.py").is_file():
            script = (docs / "example.py").read_text(encoding="utf-8")
            assert bool(examples.urls(script)) == ("https://" in script.partition("import ")[2])


def test_ask(server):
    """A server that fails, limits the rate, drops the connection or is not there; not one that answers,
    whatever it says of the request."""
    for status in (408, 429, 500, 503):
        assert examples.ask(f"{server}/{status}") == f"{server}/{status}: HTTP {status}"
    for url in (f"{server}/drop", "http://127.0.0.1:9/x", "http://no-such-host.invalid/x"):
        assert (examples.ask(url) or "").startswith(f"{url}: ")
    for status in (200, 206, 400, 401, 403, 404, 410, 416):
        assert examples.ask(f"{server}/{status}") is None


def test_outage(monkeypatch):
    """One where each time it is asked the server is down; not where it answers once, whenever."""
    monkeypatch.setattr(examples.time, "sleep", lambda _s: None)
    for answers, want in (([None], None), (["a", "b", "c", "d", None], None), (["a", "b", "c", "d", "e"], "e")):
        left = iter(answers)
        monkeypatch.setattr(examples, "ask", lambda _url, left=left: next(left))
        assert examples.outage("https://a.test/") == want
        assert list(left) == []


def test_run(tmp_path, monkeypatch, capfd):
    """None of an example that runs; the end of the error of one that fails, whose whole error is shown."""
    fake_uv(tmp_path, monkeypatch, 'case "$5" in *good*) exit 0;; esac; echo first >&2; echo "Error: last" >&2; exit 1')
    for name, want in (("good.py", None), ("bad.py", "Error: last")):
        (tmp_path / name).write_text(SCRIPT)
        assert examples.run(tmp_path / name, Path("/w/x.whl"), tmp_path) == want
    assert "first\nError: last\n" in capfd.readouterr().err


def test_run_past_its_limit(tmp_path, monkeypatch, capfd):
    """It is ended with its children, and what it wrote is shown."""
    fake_uv(tmp_path, monkeypatch, f"echo detail >&2; (sleep 3; touch {tmp_path}/late) & wait")
    monkeypatch.setattr(examples, "TIMEOUT", 1)
    (tmp_path / "e.py").write_text(SCRIPT)
    assert examples.run(tmp_path / "e.py", Path("/w/x.whl"), tmp_path) == "it ran past 1 s"
    assert "detail" in capfd.readouterr().err
    time.sleep(3)
    assert not (tmp_path / "late").exists()


def fake_uv(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, body: str) -> None:
    """A `uv` first on PATH that runs `body`, a shell's, whose $5 is the example."""
    (tmp_path / "bin").mkdir()
    uv = tmp_path / "bin" / "uv"
    uv.write_text(f"#!/bin/sh\n{body}\n")
    uv.chmod(0o755)
    monkeypatch.setenv("PATH", f"{uv.parent}:{os.environ['PATH']}")


def test_verdict():
    """An example that runs; one whose server has an outage; and one that fails with it up, and then runs or
    not, whatever its server does by then."""
    cases = [
        ([None], [], ("ok", "")),
        (["x", None], [None], ("retried", "x")),
        (["x"], ["a: down"], ("unavailable", "a: down (it failed with: x)")),
        (["x", "x"], [None], ("failed", "x")),
        (["x", "y"], [None], ("failed", "x; then: y")),
    ]
    for errors, down, want in cases:
        e, d = iter(errors), iter(down)
        assert examples.verdict(lambda e=e: next(e), lambda d=d: next(d)) == want
        assert [list(e), list(d)] == [[], []]


def test_requirement():
    """The wheel's refkv, with the header's extras, for every example."""
    wheel = Path("/w/refkv-0.0.0-cp312-abi3-linux.whl")
    assert examples.requirement(SCRIPT, wheel) == f"refkv[zarr,images] @ {wheel.as_uri()}"
    assert examples.requirement('# dependencies = ["refkv"]\n', wheel) == f"refkv @ {wheel.as_uri()}"
    for docs in paths.each("docs").values():
        if (docs / "example.py").is_file():
            assert wheel.as_uri() in examples.requirement((docs / "example.py").read_text(encoding="utf-8"), wheel)


def test_a_script_without_refkv():
    with pytest.raises(ValueError, match="does not name refkv"):
        examples.requirement("# dependencies = []\n", Path("/w/x.whl"))


def test_an_example_that_does_not_parse_stops_no_other(tmp_path, monkeypatch, capsys):
    """Its error is its own, and the run goes on."""
    docs = {name: tmp_path / name for name in ("bad", "good")}
    for name, d in docs.items():
        d.mkdir()
        (d / "example.py").write_text("def (" if name == "bad" else SCRIPT)
    monkeypatch.setattr(examples.paths, "each", lambda _kind: docs)
    monkeypatch.setattr(examples, "build", lambda d: d / "w.whl")
    monkeypatch.setattr(examples, "run", lambda *_a: None)
    assert examples.main([str(tmp_path / "out")]) == 1
    said = capsys.readouterr().out
    assert "ok: 1\n" in said
    assert "failed: bad: SyntaxError" in said
