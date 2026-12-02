"""Runs every format's example (formats/<p>/docs/example.py) as a user does, `uv run --script` in the
environment its PEP 723 header gives, but with this checkout's refkv in place of the release the header
names, so that a change that breaks an example shows here.

    uv run --no-project python tools/examples.py <out dir>    # `just examples-standalone`

Each writes its figure into `<out dir>`. An example reads public data, so one that fails is asked why:
each URL its error names is requested here, with no refkv. A server that does not answer, or answers
with an error of its own (tools/proxy.py's `upstream_failure`: an outage), is reported and fails nothing;
a file that is gone (404) fails, for its example must name another. An example whose servers answer is
run once more, since an outage may have just ended, and fails if it fails again.
"""

from __future__ import annotations

import os
import re
import subprocess
import sys
import urllib.request
from collections.abc import Callable
from pathlib import Path

import paths
from proxy import UA, upstream_failure

URL = re.compile(r"https?://[^\s'\"<>()\[\]]+")
LINES = 5  # of an error's end: its message, and a cause's


def request(url: str) -> None:
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": UA, "Range": "bytes=0-0"}),  # noqa: S310 (an example's)
                                timeout=60):
        pass


def outage(error: str, ask: Callable[[str], None] = request) -> str | None:
    """The first URL the end of `error` names whose server has an outage, and what it answers; or None."""
    for found in dict.fromkeys(URL.findall("\n".join(error.strip().splitlines()[-LINES:]))):
        url = found.rstrip(".,:;")
        try:
            ask(url)
        except Exception as e:  # noqa: BLE001 (what upstream_failure tells apart)
            if (failure := upstream_failure(e)) is not None and failure[1] == "outage":
                return f"{url}: {type(e).__name__}: {e}"
    return None


def refkv(example: str) -> str:
    """The requirement of this checkout's refkv with the extras that the PEP 723 header of `example`, a
    script's text, asks of it."""
    m = re.search(r'^# .*"refkv(\[[\w,-]+\])?[^"]*"', example, re.MULTILINE)
    if m is None:
        raise ValueError("the script's header does not name refkv")
    return f"refkv{m.group(1) or ''} @ {paths.PYTHON.as_uri()}"


def run(example: Path, out: Path) -> str | None:
    """None where the example ran, else the end of its error."""
    # --with: a layer above the script's environment, whose refkv the script then imports
    own = refkv(example.read_text(encoding="utf-8"))
    p = subprocess.run(["uv", "run", "--with", own, "--script", str(example)], cwd=out, check=False,
                       stderr=subprocess.PIPE, text=True, errors="replace", env={**os.environ, "MPLBACKEND": "Agg"})
    sys.stderr.write(p.stderr)
    return p.stderr if p.returncode else None


def verdict(once: Callable[[], str | None], down: Callable[[str], str | None] = outage) -> tuple[str, str]:
    """`ok`, `unavailable` or `failed`, and why, of an example that `once` runs."""
    for _ in range(2):
        error = once()
        if error is None:
            return "ok", ""
        if (why := down(error)) is not None:
            return "unavailable", why
    return "failed", error.strip().splitlines()[-1] if error.strip() else "no error"


def main(argv: list[str]) -> int:
    out = Path(argv[0]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    found: dict[str, dict[str, str]] = {"ok": {}, "unavailable": {}, "failed": {}}
    for p, docs in paths.each("docs").items():
        example = docs / "example.py"
        if not example.is_file():
            continue
        print(f"== {p}", flush=True)
        kind, why = verdict(lambda example=example: run(example, out))
        found[kind][p] = why
        print(f"   {kind} {why}", flush=True)
    for kind, examples in found.items():
        print(f"{kind}: {len(examples)}")
    for kind, level in (("unavailable", "warning"), ("failed", "error")):
        for p, why in found[kind].items():
            print(f"{kind}: {p}: {why}")
            if os.environ.get("GITHUB_ACTIONS") == "true":
                print(f"::{level} title=The {p} example {kind}::{why}")
    return 1 if found["failed"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
