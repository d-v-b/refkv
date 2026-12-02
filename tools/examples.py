"""Runs every format's example (formats/<p>/docs/example.py) as a user does, `uv run --script` in the
environment its PEP 723 header gives, but with this checkout's refkv, built first as one wheel, in front of
the one the header names (a release, or the repository's main), so that a change that breaks an example
shows here.

    uv run --no-project python tools/examples.py <out dir>    # `just examples-standalone`

Each writes its figure into `<out dir>`. An example reads public data, and an outage of its server fails
nothing, but is reported. An example that fails has an outage where both of two signs say so:

- its error is the network's (NETWORK: no connection, a connection cut short, a timeout, HTTP 408, 429 or
  5xx). Any other fails the run at once: 403 and 404, with which a server answers a wrong request of refkv's
  or says that a file is gone, and every error of Python's;
- a server that its own code names fails one at least of ASKED requests made here, with no refkv, to the URL
  that code holds, never to one refkv built.

Where its error is the network's and its servers answer every time, it is run once more, for an outage may have
just ended; a second run that passes is reported, for a failure that comes and goes may be refkv's.

What this cannot tell from an outage is an error of refkv's that looks like the network's, on a night the
server fails too: it is in the report, and fails the next night the server does not.
"""

from __future__ import annotations

import ast
import contextlib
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

import paths
from proxy import UA

TIMEOUT = 420  # seconds, of one run of one example, uv's building of its environment included
ASKED = 5  # times, PAUSE seconds apart: EBI's server drops every other request on some days
PAUSE = 2.0
ASK_TIMEOUT = 20  # seconds, of one request
OUTAGES = (408, 429)  # and any 5xx
LATE = "it ran past"
# the last line of an error of the network's: Python's, or refkv's of one (`...: HTTP 503`)
NETWORK = re.compile(
    rf"^{LATE} "
    r"|\b(?:ConnectionError|Connection(?:Refused|Reset|Aborted)Error|BrokenPipeError|RemoteDisconnected"
    r"|IncompleteRead|BadStatusLine|TimeoutError|timed out|gaierror|SSL\w*Error|URLError|urlopen error)\b"
    r"|\bHTTP(?: Error)? (?:408|429|5\d\d)\b")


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
    """What is wrong with the server of `url`, requested once, or None where it answers."""
    try:
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": UA, "Range": "bytes=0-0"}),  # noqa: S310 (an example's)
                                    timeout=ASK_TIMEOUT):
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


def run(example: Path, wheel: Path, out: Path) -> str | None:
    """None where the example ran, else the end of its error."""
    own = requirement(example.read_text(encoding="utf-8"), wheel)
    # --with: a layer above the script's environment, whose refkv the script then imports
    command = ["uv", "run", "--with", own, "--script", str(example)]
    # a session of its own, whose processes end with it, so that none writes beside the next run
    p = subprocess.Popen(command, cwd=out, stderr=subprocess.PIPE, text=True, errors="replace",
                         start_new_session=True, env={**os.environ, "MPLBACKEND": "Agg"})
    late, said = "", ""
    try:
        said = p.communicate(timeout=TIMEOUT)[1]
    except subprocess.TimeoutExpired:
        late = f"{LATE} {TIMEOUT} s"
    finally:  # past the limit, and where this script is interrupted
        if p.poll() is None:
            end(p.pid)
    if late:
        with contextlib.suppress(subprocess.TimeoutExpired):  # a process that left the session holds the pipe
            said = p.communicate(timeout=10)[1]
    sys.stderr.write(said)
    return late or ((said.strip().splitlines() or ["it wrote no error"])[-1] if p.returncode else None)


def end(session: int) -> None:
    """End the processes of `session`; one that is gone, or not ours to end, has no more to write."""
    with contextlib.suppress(ProcessLookupError, PermissionError):
        os.killpg(session, signal.SIGKILL)


def verdict(once: Callable[[], str | None], down: Callable[[], str | None]) -> tuple[str, str]:
    """Of an example that `once` runs and whose servers `down` asks: `ok`; `failed`, with its error;
    `unavailable`, with the outage it failed in; or `retried`, where the second run passed, with the first's
    error (the module's docstring says which is which)."""
    errors: list[str] = []
    for _ in range(2):
        if (error := once()) is None:
            return ("retried", errors[0]) if errors else ("ok", "")
        errors.append(error)
        if NETWORK.search(error) is None:
            break
        if (why := down()) is not None:
            return "unavailable", f"{why} (it failed with: {error})"
    return "failed", "; then: ".join(dict.fromkeys(errors))


def build(to: Path) -> Path:
    """This checkout's wheel, built into `to`."""
    subprocess.run(["uv", "build", "--wheel", "--out-dir", str(to), str(paths.PYTHON)], check=True)
    return next(to.glob("refkv-*.whl"))


def main(argv: list[str]) -> int:
    out = Path(argv[0]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    found: dict[str, dict[str, str]] = {"ok": {}, "retried": {}, "unavailable": {}, "failed": {}}
    hung: dict[str, str] = {}  # the hosts whose example ran past its limit in an outage, which the next would too
    with tempfile.TemporaryDirectory() as d:
        wheel = build(Path(d))
        for p, docs in paths.each("docs").items():
            example = docs / "example.py"
            if not example.is_file():
                continue
            print(f"== {p}", flush=True)
            try:
                own = urls(example.read_text(encoding="utf-8"))
                hosts = {urllib.parse.urlsplit(u).netloc for u in own}
                if known := next((hung[h] for h in sorted(hosts) if h in hung), None):
                    kind, why = "unavailable", f"{known}, and not run"
                else:
                    kind, why = verdict(lambda example=example: run(example, wheel, out),
                                        lambda own=own: next((w for u in own if (w := outage(u))), None))
                if kind == "unavailable" and f"failed with: {LATE}" in why:
                    hung |= dict.fromkeys(hosts, why)
            except Exception as e:  # noqa: BLE001 (the example's own: the others still run)
                kind, why = "failed", f"{type(e).__name__}: {e}"
            found[kind][p] = why
            print(f"   {kind} {why}", flush=True)
    for kind, examples in found.items():
        print(f"{kind}: {len(examples)}")
    for kind, level in (("retried", "warning"), ("unavailable", "warning"), ("failed", "error")):
        for p, why in found[kind].items():
            print(f"{kind}: {p}: {why}")
            if os.environ.get("GITHUB_ACTIONS") == "true":
                print(f"::{level} title=The {p} example {kind}::{why}")
    return 1 if found["failed"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
