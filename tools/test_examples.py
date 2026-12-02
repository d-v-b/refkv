"""tools/examples.py: what an example that does not run is put down to."""

import threading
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
print("no url: https://c.test", "ftp://d.test")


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
    """Those of a script's code, not of its docstrings or of a string that is not one; and each example's."""
    assert examples.urls(SCRIPT) == ["https://a.test/d/", "https://b.test/"]
    for docs in paths.each("docs").values():
        if (docs / "example.py").is_file() and "https://" in (docs / "example.py").read_text(encoding="utf-8"):
            examples.urls((docs / "example.py").read_text(encoding="utf-8"))


def test_outage(server):
    """A server that fails, limits the rate, drops the connection or is not there; not one that answers,
    whatever it says of the request."""
    for status in (408, 429, 500, 503):
        assert examples.outage(f"{server}/{status}") == f"{server}/{status}: HTTP {status}"
    for url in (f"{server}/drop", "http://127.0.0.1:9/x", "http://no-such-host.invalid/x"):
        assert (examples.outage(url) or "").startswith(f"{url}: ")
    for status in (200, 206, 400, 401, 403, 404, 410, 416):
        assert examples.outage(f"{server}/{status}") is None


def test_verdict():
    """An example that runs, at once or the second time; one whose server has an outage, at once or after
    it failed with it up; and one that fails with it up."""
    cases = [
        ([None], [], ("ok", "")),
        (["x", None], [None], ("retried", "x")),
        (["x"], ["a: down"], ("unavailable", "a: down (it failed with: x)")),
        (["x", "y"], [None, "a: down"], ("unavailable", "a: down (it failed with: y)")),
        (["x", "y"], [None, None], ("failed", "y")),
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
