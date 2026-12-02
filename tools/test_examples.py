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
    """The first request that its server fails, of ASKED; none where it answers each."""
    monkeypatch.setattr(examples.time, "sleep", lambda _s: None)
    for answers, want in (([None] * 5, None), (["a"], "a"), ([None, None, None, None, "b"], "b")):
        left = iter(answers)
        monkeypatch.setattr(examples, "ask", lambda _url, left=left: next(left))
        assert examples.outage("https://a.test/") == want
        assert list(left) == []


def test_network():
    """The last lines of errors of the network's, and of those that are not."""
    for line in (
        "ConnectionRefusedError: [Errno 111] Connection refused",
        "http.client.RemoteDisconnected: Remote end closed connection without response",
        "socket.gaierror: [Errno -2] Name or service not known",
        "http.client.IncompleteRead: IncompleteRead(1015470 bytes read, 287747 more expected)",
        "TimeoutError: The read operation timed out",
        "urllib.error.HTTPError: HTTP Error 503: Service Unavailable",
        "refkv.errors.ResolutionError: https://a.test/x.svs: HTTP 503",
        "refkv.errors.ResolutionError: https://a.test/x.svs: HTTP 429",
        "refkv.host.stores.ListingFailed: https://a.test/?list-type=2: <urlopen error [Errno 111] Connection refused>",
        "it ran past 420 s",
    ):
        assert examples.NETWORK.search(line), line
    for line in (
        "AttributeError: 'ReferenceStore' object has no attribute 'save_vzip'",
        "refkv.errors.Rejected: not a file of any supported format",
        "refkv.host.planner._FatalError: https://a.test/x.czi: HTTP 404 for a range of its first bytes",
        "refkv.errors.ResolutionError: https://a.test/x: HTTP 403",
        "urllib.error.HTTPError: HTTP Error 401: Unauthorized",
        "ValueError: the array is 503 wide",
        "it wrote no error",
    ):
        assert not examples.NETWORK.search(line), line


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
    """An example that runs, at once or the second time; one with an error of the network's whose server fails
    too, the first time or the second; and those that fail: with another error, whose server is not asked, and
    with the network's twice, the server answering."""
    net, other = "TimeoutError: timed out", "AttributeError: no"
    cases = [
        ([None], [], ("ok", "")),
        ([net, None], [None], ("retried", net)),
        ([net], ["a: down"], ("unavailable", f"a: down (it failed with: {net})")),
        ([net, net], [None, "a: down"], ("unavailable", f"a: down (it failed with: {net})")),
        ([other], [], ("failed", other)),
        ([net, other], [None], ("failed", f"{net}; then: {other}")),
        ([net, net], [None, None], ("failed", net)),
    ]
    for errors, down, want in cases:
        e, d = iter(errors), iter(down)
        assert examples.verdict(lambda e=e: next(e), lambda d=d: next(d)) == want
        assert [list(e), list(d)] == [[], []]


def test_a_host_that_hangs_is_waited_for_once(tmp_path, monkeypatch, capsys):
    """The examples after one that ran past its limit in an outage of the same host are not run; the others are."""
    docs = {name: tmp_path / name for name in ("a", "b", "c")}
    for name, d in docs.items():
        d.mkdir()
        host = "up.test" if name == "c" else "hangs.test"
        (d / "example.py").write_text(f'# dependencies = ["refkv"]\nURL = "https://{host}/{name}"\n')
    ran: list[str] = []

    def run(example: Path, _wheel: Path, _out: Path) -> str | None:
        ran.append(example.parent.name)
        return None if example.parent.name == "c" else f"{examples.LATE} 420 s"

    monkeypatch.setattr(examples.paths, "each", lambda _kind: docs)
    monkeypatch.setattr(examples, "build", lambda d: d / "w.whl")
    monkeypatch.setattr(examples, "run", run)
    monkeypatch.setattr(examples, "outage", lambda url: f"{url}: TimeoutError")
    assert examples.main([str(tmp_path / "out")]) == 0
    assert ran == ["a", "c"]
    said = capsys.readouterr().out
    assert "ok: 1\n" in said
    assert "unavailable: 2\n" in said
    assert "unavailable: b: https://hangs.test/a: TimeoutError" in said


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
