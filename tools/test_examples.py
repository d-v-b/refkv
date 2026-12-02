"""tools/examples.py: what an example that does not run is put down to."""

import errno
import os
import subprocess
import sys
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
    """A server that answers a path with the status it names, closes the connection on /drop, and cuts its
    body short on /cut."""

    class Handler(BaseHTTPRequestHandler):
        @override
        def log_message(self, format: str, *args: object) -> None:
            pass

        def do_GET(self) -> None:
            if self.path == "/drop":
                self.close_connection = True
                return
            cut = self.path == "/cut"
            self.send_response(206 if cut else int(self.path[1:]))
            self.send_header("Content-Length", "9" if cut else "0")
            self.end_headers()
            self.wfile.write(b"12345" if cut else b"")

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
    """A server that fails, limits the rate, drops the connection, cuts a body or is not there; not one that
    answers, whatever it says of the request."""
    for status in (408, 429, 500, 503):
        assert examples.ask(f"{server}/{status}") == f"{server}/{status}: HTTP {status}"
    for url in (f"{server}/drop", f"{server}/cut", "http://127.0.0.1:9/x", "http://no-such-host.invalid/x"):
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


def test_run(tmp_path, monkeypatch, capfd):
    """None of an example that runs. Of one that fails, the exception that ended it, whatever is written after
    it, and whether that is the network's: by its type, by its cause or what it replaced, or by its status; not
    by what was handled when it was raised. Without one, its status and last line; and whether it started. Its
    whole error is shown."""
    fake_uv(tmp_path, monkeypatch, 'case "$5" in *unbuilt*) echo "cause: no route" >&2; exit 2;; esac; '
                                   f'exec {sys.executable} "$5"')
    head = ("import atexit, errno, http.client, os, socket, ssl, sys, urllib.error\n"
            "atexit.register(lambda: print('Task was destroyed\\nRuntimeError: no', file=sys.stderr))\n")
    caught = "try:\n    raise TimeoutError('late')\nexcept OSError as e:\n    raise ValueError('x')"
    http404 = "urllib.error.HTTPError('u', 404, 'Gone', None, None)"
    cases = [
        ("pass", None),
        *((f"raise {error}", (text, True)) for error, text in (
            ("ConnectionRefusedError(111, 'no')", "ConnectionRefusedError: [Errno 111] no"),
            ("http.client.RemoteDisconnected('gone')", "RemoteDisconnected: gone"),
            ("http.client.IncompleteRead(b'a', 2)", "IncompleteRead: IncompleteRead(1 bytes read, 2 more expected)"),
            ("socket.gaierror(-2, 'no name')", "gaierror: [Errno -2] no name"),
            ("ssl.SSLError('eof')", "SSLError: ('eof',)"),
            ("TimeoutError('timed\\n out')", "TimeoutError: timed out"),
            ("OSError(errno.ENETUNREACH, 'no net')", f"OSError: [Errno {errno.ENETUNREACH}] no net"),
            ("OSError(errno.EHOSTUNREACH, 'no host')", f"OSError: [Errno {errno.EHOSTUNREACH}] no host"),
            ("urllib.error.URLError(TimeoutError('t'))", "URLError: <urlopen error t>"),
            ("urllib.error.HTTPError('u', 503, 'Busy', None, None)", "HTTPError: HTTP Error 503: Busy"),
            ("ValueError('https://a.test/x: HTTP 429')", "ValueError: https://a.test/x: HTTP 429"),
        )),
        (f"{caught} from e", ("ValueError: x", True)),
        (f"{caught} from None", ("ValueError: x", True)),
        (caught, ("ValueError: x", False)),
        *((f"raise {error}", (text, False)) for error, text in (
            ("AttributeError('no')", "AttributeError: no"),
            ("ValueError('the array is 503 wide')", "ValueError: the array is 503 wide"),
            ("FileNotFoundError(2, 'none')", "FileNotFoundError: [Errno 2] none"),
            ("OSError('https://a.test/x: HTTP 404')", "OSError: https://a.test/x: HTTP 404"),
            (http404, "HTTPError: HTTP Error 404: Gone"),
        )),
        ("a, b = ValueError('a'), ValueError('b')\na.__cause__, b.__cause__ = b, a\nraise a", ("ValueError: a", False)),
        ("print('detail', file=sys.stderr, flush=True); os._exit(3)", ("status 3: detail", False)),
    ]
    example = tmp_path / "e.py"
    for body, want in cases:
        example.write_text(f"{SCRIPT.partition('BASE')[0]}{head}{body}\n")
        assert examples.run(example, Path("/w/x.whl"), tmp_path) == (want and examples.Failure(*want)), body
        said = capfd.readouterr().err
        assert want is None or want[0].partition(": ")[2].split()[-1] in said, body
    example = tmp_path / "unbuilt.py"
    example.write_text(SCRIPT)
    unbuilt = examples.Failure("status 2: cause: no route", network=False, started=False)
    assert examples.run(example, Path("/w/x.whl"), tmp_path) == unbuilt


def test_run_past_its_limit(tmp_path, monkeypatch, capfd):
    """It is ended with its children, and what it wrote is shown."""
    fake_uv(tmp_path, monkeypatch, f"echo detail >&2; (sleep 5; touch {tmp_path}/late) & wait")
    monkeypatch.setattr(examples, "TIMEOUT", 2)
    (tmp_path / "e.py").write_text(SCRIPT)
    late = examples.Failure("it ran past 2 s", network=True, started=False)
    assert examples.run(tmp_path / "e.py", Path("/w/x.whl"), tmp_path) == late
    assert "detail" in capfd.readouterr().err
    time.sleep(4)
    assert not (tmp_path / "late").exists()


def test_run_an_example_that_does_not_end(tmp_path, monkeypatch):
    """Its exception, where it has one, which a thread outlives; else that it ran past its limit, and started."""
    fake_uv(tmp_path, monkeypatch, f'exec {sys.executable} "$5"')
    monkeypatch.setattr(examples, "TIMEOUT", 3)
    thread = "import threading, time\nthreading.Thread(target=time.sleep, args=(30,)).start()\n"
    for body, want in ((f"{thread}raise AttributeError('no')", examples.Failure("AttributeError: no", network=False)),
                       (thread, examples.Failure("it ran past 3 s", network=True))):
        (tmp_path / "e.py").write_text(f"{SCRIPT.partition('BASE')[0]}{body}\n")
        assert examples.run(tmp_path / "e.py", Path("/w/x.whl"), tmp_path) == want


def test_a_child_that_outlives_its_example(tmp_path, monkeypatch):
    """It is ended too, and not waited for, though it holds the example's standard error."""
    fake_uv(tmp_path, monkeypatch, f"(sleep 2; touch {tmp_path}/late) & exit 0")
    (tmp_path / "e.py").write_text(SCRIPT)
    assert examples.run(tmp_path / "e.py", Path("/w/x.whl"), tmp_path) is None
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
    too, the first time or the second, and one that never started, whose packages' server fails; and those that
    fail: with another error, whose server is not asked, and with either of the two, the servers answering."""
    net, other = examples.Failure("late", network=True), examples.Failure("no", network=False)
    unbuilt = examples.Failure("uv", network=False, started=False)
    cases: list[tuple[list[examples.Failure | None], list[tuple[bool, str | None]], tuple[str, str]]] = [
        ([None], [], ("ok", "")),
        ([net, None], [(True, None)], ("retried", "late")),
        ([net], [(True, "a: down")], ("unavailable", "a: down (it failed with: late)")),
        ([net, net], [(True, None), (True, "a: down")], ("unavailable", "a: down (it failed with: late)")),
        ([unbuilt], [(False, "p: down")], ("unavailable", "p: down (it failed with: uv)")),
        ([other], [], ("failed", "no")),
        ([net, other], [(True, None)], ("failed", "late; then: no")),
        ([net, net], [(True, None), (True, None)], ("failed", "late")),
        ([unbuilt, unbuilt], [(False, None), (False, None)], ("failed", "uv")),
    ]
    for failures, answers, want in cases:
        runs, left = iter(failures), iter(answers)
        asked: list[bool] = []

        def down(started: bool, asked: list[bool] = asked,
                 left: Iterator[tuple[bool, str | None]] = left) -> str | None:
            asked.append(started)
            return next(left)[1]

        assert examples.verdict(lambda runs=runs: next(runs), down) == want
        assert [list(runs), asked] == [[], [started for started, _ in answers]]


def test_an_outage_that_holds_an_example_is_waited_for_once(tmp_path, monkeypatch, capsys):
    """The examples after one that an outage held past HELD are not run where they read the same host; the
    others are, and so are those of a host whose outage showed at once."""
    hosts = {"a": "hangs.test", "b": "hangs.test", "c": "up.test", "d": "refuses.test", "e": "refuses.test"}
    docs = {name: tmp_path / name for name in hosts}
    for name, d in docs.items():
        d.mkdir()
        (d / "example.py").write_text(f'# dependencies = ["refkv"]\nURL = "https://{hosts[name]}/{name}"\n')
    ran: list[str] = []
    now = [0.0]

    def run(example: Path, _wheel: Path, _out: Path) -> examples.Failure | None:
        name = example.parent.name
        ran.append(name)
        now[0] += examples.HELD + 1 if name == "a" else 1
        return None if name == "c" else examples.Failure("late", network=True)

    monkeypatch.setattr(examples.paths, "each", lambda _kind: docs)
    monkeypatch.setattr(examples, "build", lambda d: d / "w.whl")
    monkeypatch.setattr(examples, "run", run)
    monkeypatch.setattr(examples, "outage", lambda url: f"{url}: TimeoutError")
    monkeypatch.setattr(examples.time, "monotonic", lambda: now[0])
    assert examples.main([str(tmp_path / "out")]) == 0
    assert ran == ["a", "c", "d", "e"]
    said = capsys.readouterr().out
    assert "ok: 1\n" in said
    assert "unavailable: 4\n" in said
    assert "unavailable: b: https://hangs.test/a: TimeoutError" in said


def test_an_example_that_never_started(tmp_path, monkeypatch, capsys):
    """The servers of the packages are asked, not its own; held by one of them, no other example is run; and each
    is annotated."""
    docs = {name: tmp_path / name for name in ("a", "b")}
    for name, d in docs.items():
        d.mkdir()
        (d / "example.py").write_text(f'# dependencies = ["refkv"]\nURL = "https://{name}.test/x"\n')
    now = [0.0]
    asked: list[str] = []

    def run(_example: Path, _wheel: Path, _out: Path) -> examples.Failure:
        now[0] += examples.HELD + 1
        return examples.Failure("uv", network=False, started=False)

    def outage(url: str) -> str | None:
        asked.append(url)
        return f"{url}: down" if url == examples.PACKAGES[1] else None

    monkeypatch.setattr(examples.paths, "each", lambda _kind: docs)
    monkeypatch.setattr(examples, "build", lambda d: d / "w.whl")
    monkeypatch.setattr(examples, "run", run)
    monkeypatch.setattr(examples, "outage", outage)
    monkeypatch.setattr(examples.time, "monotonic", lambda: now[0])
    monkeypatch.setenv("GITHUB_ACTIONS", "true")
    assert examples.main([str(tmp_path / "out")]) == 0
    assert asked == list(examples.PACKAGES[:2])
    said = capsys.readouterr().out
    for name in docs:
        assert f"::warning title=The {name} example unavailable::{examples.PACKAGES[1]}: down" in said


def test_the_hook_imports_nothing(tmp_path):
    """A module the example uses and does not import is as missing as without the hook."""
    body = "import sys\nprint(*sorted(sys.modules))\n"
    example = tmp_path / "e.py"
    example.write_text(f"{SCRIPT.partition('BASE')[0]}{body}")
    loaded = [subprocess.run([sys.executable, str(example)], check=True, capture_output=True, text=True,
                             env={**os.environ, "PYTHONPATH": path, "REFKV_EXAMPLE": str(example),
                                  "REFKV_EXAMPLE_ERROR": str(tmp_path / "error")}).stdout.split()
              for path in ("", str(examples.SITE))]
    assert (tmp_path / "error").read_text() == "started\n"
    assert set(loaded[1]) - set(loaded[0]) <= {"sitecustomize"}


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
