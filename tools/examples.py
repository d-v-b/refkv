"""Runs every format's example (formats/<p>/docs/example.py) as a user does, `uv run --script` in the
environment its PEP 723 header gives, but with this checkout's refkv, built first as one wheel, in front of
the one the header names (a release, or the repository's main), so that a change that breaks an example
shows here.

    uv run --no-project python tools/examples.py <out dir>    # `just examples-standalone`

Each writes its figure into `<out dir>`. One that fails is run once more, unless it ran past TIMEOUT, and fails
the run if it fails again: the log has its error. One whose second run passes is reported. An example reads
public data, so an outage of its server fails the run too: nothing here tells one from a bug of refkv's.

The environment of the header stays beneath the wheel's, so a package that the header's refkv asks for and the
wheel's no longer does is still there.
"""

from __future__ import annotations

import contextlib
import os
import re
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

import paths

# seconds, of one run of one example, uv's building of its environment included: twice what the slowest took on a
# GitHub runner (152), and less than refkv tries a server that never answers for (378), so that this is a timeout
TIMEOUT = 300


def requirement(script: str, wheel: Path) -> str:
    """The requirement of the refkv of `wheel` with the extras the PEP 723 header of `script` asks of it."""
    m = re.search(r'^# .*"refkv(\[[\w, -]+\])?[^"]*"', script, re.MULTILINE)
    if m is None:
        raise ValueError("the script's header does not name refkv")
    return f"refkv{m.group(1) or ''} @ {wheel.as_uri()}"


def run(example: Path, wheel: Path, out: Path) -> int | None:
    """The exit status of `example`, or None where it ran past TIMEOUT."""
    own = requirement(example.read_text(encoding="utf-8"), wheel)
    # --with: a layer above the script's environment, whose refkv the script then imports. A session of its own,
    # whose processes end with it, so that none writes beside the next run
    p = subprocess.Popen(["uv", "run", "--with", own, "--script", str(example)], cwd=out, start_new_session=True,
                         env={**os.environ, "MPLBACKEND": "Agg"})
    try:
        return p.wait(timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        return None
    finally:
        with contextlib.suppress(ProcessLookupError, PermissionError):  # none is left, or none of ours
            os.killpg(p.pid, signal.SIGKILL)
        p.wait()


def verdict(example: Path, wheel: Path, out: Path) -> tuple[str, str]:
    """`ok`, `retried` (its second run passed) or `failed`, and what it did."""
    if (status := run(example, wheel, out)) == 0:
        return "ok", ""
    if status is None:
        return "failed", f"it ran past {TIMEOUT} s"
    if (again := run(example, wheel, out)) == 0:
        return "retried", f"its first run ended with status {status}, its second passed"
    return "failed", f"it ended with status {status}, then " + (
        f"ran past {TIMEOUT} s" if again is None else f"with status {again}")


def build(to: Path) -> Path:
    """This checkout's wheel, built into `to`."""
    subprocess.run(["uv", "build", "--wheel", "--out-dir", str(to), str(paths.PYTHON)], check=True)
    return next(to.glob("refkv-*.whl"))


def main(argv: list[str]) -> int:
    out = Path(argv[0]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    found: dict[str, list[str]] = {"ok": [], "retried": [], "failed": []}
    levels = {"retried": "warning", "failed": "error"}
    with tempfile.TemporaryDirectory() as d:
        wheel = build(Path(d))
        for p, docs in paths.each("docs").items():
            example = docs / "example.py"
            if not example.is_file():
                continue
            print(f"== {p}", flush=True)
            try:
                kind, why = verdict(example, wheel, out)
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
