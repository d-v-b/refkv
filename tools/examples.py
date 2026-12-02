"""Runs every format's example (formats/<p>/docs/example.py) as a user does, `uv run --script` in the
environment its PEP 723 header gives, but with this checkout's refkv, built first as one wheel, in front of
the one the header names (a release, or the repository's main), so that a change that breaks an example
shows here.

    uv run --no-project python tools/examples.py <out dir>    # `just examples-standalone`

Each writes its figure into `<out dir>`. An example reads public data. When one fails, the URLs its own code
names are requested here with no refkv, never one that refkv built, so that a wrong request of refkv's is
no outage. A server that does not answer, or answers 408, 429 or 5xx, has an outage, which is reported and
fails nothing: it is asked a few times, for one that answers any of them is up. So is one that answers
anything else, 403 and 404 among them: then the example is run once more, since an outage may have just
ended, and fails if it fails again, whatever its servers do by then. A second run that passes is reported,
for a failure that comes and goes may be refkv's.
"""

from __future__ import annotations

import ast
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from collections.abc import Callable
from pathlib import Path

import paths
from proxy import CUT, UA

TIMEOUT = 600  # seconds, of one run of one example
ASKED = 5  # times, PAUSE seconds apart, before a server counts as down: EBI's drops one in two on some days
PAUSE = 10.0
OUTAGES = (408, 429)  # and any 5xx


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
                                    timeout=60):
            return None
    except urllib.error.HTTPError as e:
        return f"{url}: HTTP {e.code}" if e.code in OUTAGES or e.code >= 500 else None
    except (OSError, *CUT) as e:
        return f"{url}: {type(e).__name__}: {e}"


def outage(url: str) -> str | None:
    """What is wrong with the server of `url`, where it is wrong each of ASKED times."""
    why = None
    for i in range(ASKED):
        if i:
            time.sleep(PAUSE)
        if (why := ask(url)) is None:
            return None
    return why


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
    # a session of its own: past the limit, uv's children end with it, and none writes beside the next run
    p = subprocess.Popen(command, cwd=out, stderr=subprocess.PIPE, text=True, errors="replace",
                         start_new_session=True, env={**os.environ, "MPLBACKEND": "Agg"})
    late = ""
    try:
        said = p.communicate(timeout=TIMEOUT)[1]
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        said, late = p.communicate()[1], f"it ran past {TIMEOUT} s"
    sys.stderr.write(said)
    return late or ((said.strip().splitlines() or ["it wrote no error"])[-1] if p.returncode else None)


def verdict(once: Callable[[], str | None], down: Callable[[], str | None]) -> tuple[str, str]:
    """Of an example that `once` runs and whose servers `down` asks: `ok`; `unavailable`, with the outage it
    failed in; `retried`, where it failed with its servers up and the second run passed, with the error; or
    `failed`, where that failed too."""
    if (first := once()) is None:
        return "ok", ""
    if (why := down()) is not None:
        return "unavailable", f"{why} (it failed with: {first})"
    if (second := once()) is None:
        return "retried", first
    return "failed", second if second == first else f"{first}; then: {second}"


def build(to: Path) -> Path:
    """This checkout's wheel, built into `to`."""
    subprocess.run(["uv", "build", "--wheel", "--out-dir", str(to), str(paths.PYTHON)], check=True)
    return next(to.glob("refkv-*.whl"))


def main(argv: list[str]) -> int:
    out = Path(argv[0]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    found: dict[str, dict[str, str]] = {"ok": {}, "retried": {}, "unavailable": {}, "failed": {}}
    with tempfile.TemporaryDirectory() as d:
        wheel = build(Path(d))
        for p, docs in paths.each("docs").items():
            example = docs / "example.py"
            if not example.is_file():
                continue
            print(f"== {p}", flush=True)
            try:
                own = urls(example.read_text(encoding="utf-8"))
                kind, why = verdict(lambda example=example: run(example, wheel, out),
                                    lambda own=own: next((w for u in own if (w := outage(u))), None))
            except (SyntaxError, ValueError) as e:  # the example's own: the others still run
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
