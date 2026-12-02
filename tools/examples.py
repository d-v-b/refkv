"""Runs every format's example (formats/<p>/docs/example.py) as a user does, `uv run --script` in the
environment its PEP 723 header gives, but with this checkout's refkv, built first as one wheel, in front of
the one the header names (a release, or the repository's main), so that a change that breaks an example
shows here.

    uv run --no-project python tools/examples.py <out dir>    # `just examples-standalone`

Each writes its figure into `<out dir>`. An example reads public data, and an outage of its server fails
nothing, but is reported. An example that fails has an outage where both of two signs say so:

- the exception that ended it (which example_site/sitecustomize.py writes down), or one that was translated into
  it, is the network's: no connection, a connection or a body cut short, a timeout, HTTP 408, 429 or 5xx; or it
  ran past TIMEOUT without one. Any other fails the run at once: 403 and 404, with which a server answers a wrong
  request of refkv's or says that a file is gone, and every error of Python's;
- a server that its own code names fails one at least of ASKED requests made here, with no refkv, to the URL
  that code holds, never to one refkv built.

One that never started, for uv did not make its environment, is judged by the second sign alone, of the
servers uv reads (PACKAGES): so a requirement of refkv's that cannot be met passes on a night one of them fails.

Where its error is the network's and its servers answer every time, it is run once more, for an outage may have
just ended; a second run that passes is reported, for a failure that comes and goes may be refkv's. One that fails
again fails the run, for nothing then says that it is not refkv's: so does a server that fails few of its
requests, which the ASKED do not meet.

What this cannot tell from an outage is an error of refkv's that looks like the network's, on a night the
server fails too: it is in the report, and fails the next night the server does not.
"""

from __future__ import annotations

import ast
import contextlib
import errno
import http.client
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path
from typing import NamedTuple

import paths
from proxy import UA

TIMEOUT = 420  # seconds, of one run of one example, uv's building of its environment included
ASKED = 5  # times, PAUSE seconds apart: EBI's server drops every other request on some days
PAUSE = 2.0
ASK_TIMEOUT = 20  # seconds, of one request
OUTAGES = (408, 429)  # and any 5xx
HELD = 180  # seconds: an outage that held an example longer is not waited for again
PACKAGES = ("https://pypi.org/simple/", "https://files.pythonhosted.org/", "https://github.com/")
BODY = 1 << 20  # bytes, of one request, so that a body that is cut short shows
# the classes and the errnos of the network's errors, and the text of refkv's own of a status
NETWORK = {"builtins.ConnectionError", "builtins.TimeoutError", "socket.gaierror", "ssl.SSLError",
           "http.client.IncompleteRead", "http.client.BadStatusLine"}
UNREACHABLE = {str(n) for n in (errno.ENETUNREACH, errno.EHOSTUNREACH, errno.ENETDOWN, errno.EHOSTDOWN)}
STATUS = re.compile(r"\bHTTP(?: Error)? (?:408|429|5\d\d)\b")
SITE = Path(__file__).parent / "example_site"


class Failure(NamedTuple):
    """How an example failed: its error, whether that is the network's, and whether the example started."""

    error: str
    network: bool
    started: bool = True


def urls(script: str) -> list[str]:
    """The http(s) URLs of the string literals of `script`, its docstrings aside: those that are a host and a
    path, whole or the start of an f-string, and nothing else."""
    tree = ast.parse(script)
    prose = {id(n.value) for n in ast.walk(tree) if isinstance(n, ast.Expr)}
    return list(dict.fromkeys(
        n.value for n in ast.walk(tree)
        if isinstance(n, ast.Constant) and isinstance(n.value, str) and id(n) not in prose
        and re.fullmatch(r"https?://[^/\s]+/\S*", n.value)))


def ask(url: str) -> str | None:
    """What is wrong with the server of `url`, whose first BODY bytes are requested once and read, or None where
    it answers."""
    req = urllib.request.Request(url, headers={"User-Agent": UA, "Range": f"bytes=0-{BODY - 1}"})  # noqa: S310 (an example's)
    try:
        with urllib.request.urlopen(req, timeout=ASK_TIMEOUT) as r:  # noqa: S310 (an example's)
            whole = r.headers.get("Content-Length") or ""
            # (of a server that ignores the range, the first BODY bytes; read(n) does not say that a body is cut)
            if len(r.read(BODY)) < min(BODY, int(whole) if whole.isdecimal() else 0):
                return f"{url}: a body cut short"
            return None
    except urllib.error.HTTPError as e:
        return f"{url}: HTTP {e.code}" if e.code in OUTAGES or e.code >= 500 else None
    except (OSError, http.client.HTTPException) as e:
        return f"{url}: {type(e).__name__}: {e}"


def outage(url: str) -> str | None:
    """What is wrong with the server of `url` the first of ASKED times that something is."""
    for i in range(ASKED):
        if i:
            time.sleep(PAUSE)
        if (why := ask(url)) is not None:
            return why
    return None


def requirement(script: str, wheel: Path) -> str:
    """The requirement of the refkv of `wheel` with the extras the PEP 723 header of `script` asks of it."""
    m = re.search(r'^# .*"refkv(\[[\w,-]+\])?[^"]*"', script, re.MULTILINE)
    if m is None:
        raise ValueError("the script's header does not name refkv")
    return f"refkv{m.group(1) or ''} @ {wheel.as_uri()}"


def network(names: str, number: str, text: str) -> bool:
    """Whether an exception is the network's, by a line of example_site/sitecustomize.py's."""
    return bool(NETWORK & set(names.split()) or number in UNREACHABLE or STATUS.search(text))


def run(example: Path, wheel: Path, out: Path) -> Failure | None:
    """None where the example ran, else how it failed."""
    own = requirement(example.read_text(encoding="utf-8"), wheel)
    # --with: a layer above the script's environment, whose refkv the script then imports
    command = ["uv", "run", "--with", own, "--script", str(example)]
    with tempfile.TemporaryDirectory() as d:
        report, said = Path(d) / "error", Path(d) / "stderr"
        path = os.pathsep.join(filter(None, (str(SITE), os.environ.get("PYTHONPATH"))))
        env = {**os.environ, "MPLBACKEND": "Agg", "PYTHONPATH": path, "REFKV_EXAMPLE": str(example),
               "REFKV_EXAMPLE_ERROR": str(report)}
        # a session of its own, whose processes end with it, so that none writes beside the next run; and a file,
        # not a pipe, which a process that outlives uv would hold open
        with said.open("wb") as stderr:
            p = subprocess.Popen(command, cwd=out, stderr=stderr, start_new_session=True, env=env)
            try:
                status = p.wait(timeout=TIMEOUT)
            except subprocess.TimeoutExpired:
                status = None
            finally:  # past the limit, where this script is interrupted, and of a process that outlives uv
                end(p.pid)
                p.wait()
        text = said.read_text(encoding="utf-8", errors="replace")
        sys.stderr.write(text)
        wrote = report.read_text(encoding="utf-8").splitlines() if report.is_file() else []
    if status == 0:
        return None
    if chain := [line.split("\t", 2) for line in wrote[1:]]:  # after its start: also of one that then did not end
        names, _, what = chain[0]
        return Failure(f"{names.split()[0].rpartition('.')[2]}: {what}", network=any(network(*e) for e in chain))
    if status is None:
        return Failure(f"it ran past {TIMEOUT} s", network=True, started=bool(wrote))
    last = (text.strip().splitlines() or ["it wrote no error"])[-1]
    return Failure(f"status {status}: {last}", network=False, started=bool(wrote))


def end(session: int) -> None:
    """End the processes of `session`; one that is gone, or not ours to end, has no more to write."""
    with contextlib.suppress(ProcessLookupError, PermissionError):
        os.killpg(session, signal.SIGKILL)


def verdict(once: Callable[[], Failure | None], down: Callable[[bool], str | None]) -> tuple[str, str]:
    """Of an example that `once` runs and whose servers `down` asks, or with False those of its packages: `ok`;
    `failed`, with its error; `unavailable`, with the outage it failed in; or `retried`, where the second run
    passed, with the first's error (the module's docstring says which is which)."""
    errors: list[str] = []
    for _ in range(2):
        if (failure := once()) is None:
            return ("retried", errors[0]) if errors else ("ok", "")
        errors.append(failure.error)
        if failure.started and not failure.network:
            break
        if (why := down(failure.started)) is not None:
            return "unavailable", f"{why} (it failed with: {failure.error})"
    return "failed", "; then: ".join(dict.fromkeys(errors))


def build(to: Path) -> Path:
    """This checkout's wheel, built into `to`."""
    subprocess.run(["uv", "build", "--wheel", "--out-dir", str(to), str(paths.PYTHON)], check=True)
    return next(to.glob("refkv-*.whl"))


def host(url: str) -> str:
    return urllib.parse.urlsplit(url).netloc


def main(argv: list[str]) -> int:
    out = Path(argv[0]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    found: dict[str, list[str]] = {"ok": [], "retried": [], "unavailable": [], "failed": []}
    levels = {"retried": "warning", "unavailable": "warning", "failed": "error"}
    held: dict[str, str] = {}  # the hosts whose outage held an example for longer than HELD, and the outage
    with tempfile.TemporaryDirectory() as d:
        wheel = build(Path(d))
        for p, docs in paths.each("docs").items():
            example = docs / "example.py"
            if not example.is_file():
                continue
            print(f"== {p}", flush=True)
            try:
                own = urls(example.read_text(encoding="utf-8"))
                if known := next((held[h] for h in map(host, (*own, *PACKAGES)) if h in held), None):
                    kind, why = "unavailable", f"{known}, and not run"
                else:
                    at = time.monotonic()
                    kind, why = verdict(
                        lambda example=example: run(example, wheel, out),
                        lambda started, own=own: next((w for u in (own if started else PACKAGES) if (w := outage(u))),
                                                      None))
                    if kind == "unavailable" and time.monotonic() - at > HELD:
                        held[host(why.partition(": ")[0])] = why  # outage's, which starts with the URL
            except Exception as e:  # noqa: BLE001 (the example's own: the others still run)
                kind, why = "failed", f"{type(e).__name__}: {e}"
            found[kind].append(f"{kind}: {p}: {why}")
            print(f"   {kind} {why}", flush=True)
            if kind in levels and os.environ.get("GITHUB_ACTIONS") == "true":
                # now, not at the end, which a run past the job's limit does not reach
                print(f"::{levels[kind]} title=The {p} example {kind}::{why}", flush=True)
    for kind, examples in found.items():
        print(f"{kind}: {len(examples)}")
    for kind in levels:
        print("".join(f"{line}\n" for line in found[kind]), end="")
    return 1 if found["failed"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
