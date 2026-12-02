"""Compares two builds of refkv, input by input: that of a commit, and this checkout's.

    just compare-builds origin/main                    # every fixture
    just compare-builds origin/main --mutants 4 --seed 0   # and mutants of each (tools/mutate.py)
    just compare-builds origin/main --public           # and the public corpus, through the proxy's cache
    just compare-builds origin/main --only czi/ --all  # some inputs, each difference printed

The commit to give is the branch's base, `$(git merge-base HEAD origin/main)`: a `main` that has moved
on shows its own changes too.

For a change that should alter no output, or only what it lists. `just outputs-check` holds the
fixtures' outputs to committed digests; this compares the IR, its forms, the stored arrays, the chunk
map, the description and the outputs whole (tools/build_record.py lists a record's parts), over
mutants too, and shows both sides. It needs no committed file and no second implementation, so it
covers every profile.

The base build is made once per commit, in `$XDG_CACHE_HOME/refkv-builds/<sha>` (`~/.cache` by
default): the commit's files, with an environment of their own. Delete the directory at any time.
This checkout's build is the environment this runs in, so run it through `just compare-builds`, which
builds it. Each build answers from processes of its own, which read the same files at the same
relative paths; a process that dies, or takes past `--timeout` seconds on an input, is started again,
and the input's record says so (a public input has half an hour, as in compare.py). A slow machine
can time one build out and not the other: a difference that names `timeout` alone is worth a second
run with `--only`.

**Expected differences.** `--expect FILE` names a TOML file of the differences the change makes on
purpose, for a reviewer to read. Each rule has every one of these members:

    [[expected]]
    parts = ["forms"]              # the parts it covers (build_record.py)
    member = "*/geometry"          # the member's path in the part, where `*` matches any text
    change = ["removed"]           # of "added", "removed" and "changed"
    inputs = "czi/*"               # the inputs' names
    why = "its stored arrays state it (PR 4)"

A difference no rule covers fails the run, and so does a rule that covers none, unless `--only`
leaves inputs out. A part that is absent from one side is one difference, its member `""`.

It writes `arrays.tsv` to `--out` (default conformance/results/builds), from this checkout's build:
each stored array with no grid, and each input with an `undescribed` mark. An array that fell back at
a limit looks like one whose storage is not modeled, so an input with an output of over 500,000
references is marked as a candidate, not as a fallback.

Exits with status 1 if a difference is not expected, a rule covers none, or a record is not whole
(`unrecorded`, build_record.py), in either build. It prints how many inputs this checkout's build
refused, by exception, so that a fault both builds share shows there.
"""

from __future__ import annotations

import argparse
import fnmatch
import io
import json
import os
import queue
import subprocess
import sys
import tarfile
import tempfile
import threading
import tomllib
from collections import Counter
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import paths

ROOT = paths.ROOT
sys.path.insert(0, str(paths.CONFORMANCE))

import corpus  # noqa: E402
import digest  # noqa: E402
import mutate  # noqa: E402

RECORD = Path(__file__).with_name("build_record.py")
VARIANTS = ("plain", "checksums", "cut", "image", "dataset")
MUTANTS = "mutants"  # the directory of the mutants, beside `fixtures`
CANDIDATE = 500_000  # references of an output past which a grid-less array may have fallen back
PUBLIC_TIMEOUT = 1800  # seconds a public input may take a build at least: its first reader fills the proxy's cache
CHANGES = ("added", "removed", "changed")
RULE = {"parts", "member", "change", "inputs", "why"}


# ---------------------------------------------------------------- the builds


def base_build(commit: str) -> tuple[Path, str]:
    """The checkout of `commit` with its environment, built if it is not there, and its full SHA."""
    sha = subprocess.run(["git", "rev-parse", "--verify", f"{commit}^{{commit}}"], cwd=ROOT, check=True,
                         capture_output=True, text=True).stdout.strip()
    top = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refkv-builds" / sha
    done = top / "built"
    if not done.exists():
        print(f"building {sha[:9]} in {top}", flush=True)
        top.mkdir(parents=True, exist_ok=True)
        files = subprocess.run(["git", "archive", sha], cwd=ROOT, check=True, capture_output=True).stdout
        with tarfile.open(fileobj=io.BytesIO(files)) as tar:
            tar.extractall(top, filter="data")
        env = {k: v for k, v in os.environ.items() if k not in ("VIRTUAL_ENV", "UV_PROJECT_ENVIRONMENT")}
        subprocess.run(["uv", "sync", "-q", "--all-groups", "--locked"], cwd=top, env=env, check=True)
        done.touch()
    return top, sha


class Worker:
    """A process of one build that answers with records (build_record.py), started when first asked
    and again after one that died or was ended."""

    def __init__(self, python: Path, source: Path, cwd: Path, timeout: float) -> None:
        self.python, self.source, self.cwd, self.timeout = python, source, cwd, timeout
        self.process: subprocess.Popen[str] | None = None

    def start(self) -> subprocess.Popen[str]:
        # its own interpreter's refkv: no PYTHONPATH of this one's
        env = {k: v for k, v in os.environ.items() if k != "PYTHONPATH"}
        p = subprocess.Popen([self.python, RECORD], cwd=self.cwd, env=env, text=True, encoding="utf-8",
                             stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        assert p.stdout is not None
        line = p.stdout.readline()
        where = Path(json.loads(line)["refkv"]) if line else None
        if where is None or not where.is_relative_to(self.source):
            p.kill()
            raise SystemExit(f"{self.python}: refkv is {where}, not the build's, below {self.source}")
        return p

    def ask(self, request: dict[str, Any]) -> str:
        p = self.process = self.process or self.start()
        assert p.stdin is not None
        assert p.stdout is not None
        late = threading.Event()

        def end() -> None:
            late.set()
            p.kill()

        timer = threading.Timer(max(self.timeout, PUBLIC_TIMEOUT) if request.get("private") else self.timeout, end)
        timer.start()
        try:
            p.stdin.write(json.dumps(request) + "\n")
            p.stdin.flush()
            line = p.stdout.readline()
        except OSError:
            line = ""
        finally:
            timer.cancel()
        if line.endswith("\n"):
            return line
        p.kill()
        status = p.wait()
        self.process = None
        how = "timeout" if late.is_set() else f"its process ended with status {status}"
        return json.dumps({"read": {"error": "died", "message": how}}) + "\n"

    def close(self) -> None:
        if self.process is not None:
            self.process.kill()
            self.process.wait()


# ---------------------------------------------------------------- differences


@dataclass(frozen=True)
class Difference:
    part: str
    member: str
    change: str  # of CHANGES
    was: Any
    now: Any

    def show(self) -> str:
        def short(v: object) -> str:
            s = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)
            return s if len(s) <= 400 else f"{s[:400]}... ({len(s)} characters)"

        sides = [f"\n    base: {short(self.was)}"] if self.change != "added" else []
        sides += [f"\n    here: {short(self.now)}"] if self.change != "removed" else []
        return f"{self.part} {self.member} {self.change}{''.join(sides)}"


def _document(v: object) -> Any:
    """The value of a string that is a JSON object or array; None for another."""
    if not isinstance(v, str) or v.lstrip()[:1] not in ("{", "["):
        return None
    try:
        return json.loads(v)
    except ValueError:
        return None


def differences(part: str, was: object, now: object, at: str = "") -> Iterator[Difference]:
    """The members of `part` that differ, each at the deepest path both sides have. A JSON document
    held as text is compared by its members, then as text."""
    below = f"{at}/" if at else ""
    if isinstance(was, dict) and isinstance(now, dict):
        for k in [*was, *(k for k in now if k not in was)]:
            if k not in now:
                yield Difference(part, f"{below}{k}", "removed", was[k], None)
            elif k not in was:
                yield Difference(part, f"{below}{k}", "added", None, now[k])
            else:
                yield from differences(part, was[k], now[k], f"{below}{k}")
    elif isinstance(was, list) and isinstance(now, list):
        for k, (a, b) in enumerate(zip(was, now, strict=False)):
            yield from differences(part, a, b, f"{below}{k}")
        n = min(len(was), len(now))
        yield from (Difference(part, f"{below}{k}", "removed", was[k], None) for k in range(n, len(was)))
        yield from (Difference(part, f"{below}{k}", "added", None, now[k]) for k in range(n, len(now)))
    elif type(was) is not type(now) or (was != now and not (was != was and now != now)):  # noqa: PLR0124 (NaN)
        a, b = _document(was), _document(now)
        found = [] if a is None or b is None else list(differences(part, a, b, at))
        yield from found or [Difference(part, at, "changed", was, now)]


def compared(was: dict[str, Any], now: dict[str, Any]) -> list[Difference]:
    """The differences of two records of an input, part by part."""
    out = []
    for part in [*was, *(p for p in now if p not in was)]:
        if part == "unrecorded":
            out.append(Difference(part, "", "changed", was.get(part), now.get(part)))
        elif part not in now or part not in was:
            out.append(Difference(part, "", "added" if part in now else "removed", was.get(part), now.get(part)))
        else:
            out += differences(part, was[part], now[part])
    return out


@dataclass
class Rule:
    """A difference the change makes on purpose; `count` is how many it covered."""

    parts: list[str]
    member: str
    change: list[str]
    inputs: str
    why: str
    count: int = field(default=0)

    def covers(self, name: str, d: Difference) -> bool:
        return (d.part in self.parts and d.change in self.change and fnmatch.fnmatchcase(name, self.inputs)
                and fnmatch.fnmatchcase(d.member, self.member))


def rules(path: Path) -> list[Rule]:
    """The rules of a file of expected differences; ValueError for one not in its form."""
    doc = tomllib.loads(path.read_text(encoding="utf-8"))
    if set(doc) - {"expected"}:
        raise ValueError(f"{path}: holds {', '.join(sorted(set(doc) - {'expected'}))}, not only [[expected]]")
    out = []
    for k, r in enumerate(doc.get("expected", [])):
        if set(r) != RULE or not str(r["why"]).strip():
            raise ValueError(f"{path}: rule {k + 1} must have {', '.join(sorted(RULE))}, and no other member")
        if not isinstance(r["parts"], list) or not isinstance(r["change"], list) or set(r["change"]) - set(CHANGES):
            raise ValueError(f"{path}: rule {k + 1}: `parts` is a list, and `change` a list of {', '.join(CHANGES)}")
        out.append(Rule(**r))
    return out


# ---------------------------------------------------------------- the inputs


def request(name: str, where: str, url: str | None, *, public: bool = False) -> dict[str, Any]:
    """The request for an input; a public one's output is written plain alone, since checksums read
    every byte."""
    return {"input": name, "where": where, "url": url, "private": public,
            "variants": ["plain"] if public else list(VARIANTS)}


def fixtures() -> list[dict[str, Any]]:
    return [request(name, *digest.location(name)) for name in digest.inputs()]


def mutants(top: Path, count: int, seed: int) -> list[dict[str, Any]]:
    """Mutants of the fixtures, written to `top/mutants`, each named `mutants/<profile>/...`."""
    mutate.main([str(top / MUTANTS), str(count), str(seed)])
    tree = paths.FixtureTree.under(top / MUTANTS)
    return [request(f"{MUTANTS}/{key}", f"{MUTANTS}/{key}",
                    f"https://data.example/{key}" if key.endswith("/") else None) for key in corpus.inputs(tree)]


def public() -> list[dict[str, Any]]:
    """The public corpus, through the caching proxy that compare.py reads it through."""
    import compare  # noqa: PLC0415 (it imports the frozen reference, which no other input needs)
    proxy = compare.Proxy(paths.fixture_tree(), Path("/tmp/vzip-proxy-cache"))  # noqa: S108 (compare.py's)
    os.environ["HF_ENDPOINT"] = proxy.hub_endpoint  # the workers inherit it
    return [request(f"public/{name}", where, None, public=True)
            for name, where, *_ in compare.corpus(proxy, paths.fixture_tree(), False, False)
            if not name.startswith("fixture-")]


# ---------------------------------------------------------------- the run


def report(name: str, now: dict[str, Any]) -> list[str]:
    """The lines of arrays.tsv for an input: its arrays with no grid, and its `undescribed` mark."""
    stored = now.get("stored")
    if not isinstance(stored, dict):
        return []
    entries = now.get("output.plain", {}).get("entries", {})
    references = sum(isinstance(v, list) for v in entries.values())
    profile = now["read"].get("profile", "")
    note = "candidate" if references > CANDIDATE else ""
    out = [f"{name}\t{profile}\tno grid\t{a['path'] or a['element']}\t{a['index']}\t{references}\t{note}"
           for a in stored["arrays"] if a["grid"] is None]
    if stored["undescribed"]:
        out.append(f"{name}\t{profile}\tundescribed\t{json.dumps(stored['undescribed'])}\t\t{references}\t{note}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("base", help="the commit to compare with")
    ap.add_argument("--mutants", type=int, default=0, metavar="N", help="also N mutants of each fixture")
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--public", action="store_true", help="also the public corpus (network)")
    ap.add_argument("--only", default="", help="only the inputs whose names hold this")
    ap.add_argument("--expect", type=Path, help="the expected differences, a TOML file")
    ap.add_argument("--all", action="store_true", help="print every difference, not each input's first")
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 4,
                    help="pairs of processes, one of each build, which a pair asks in turn")
    ap.add_argument("--timeout", type=float, default=60, help="seconds an input may take a build")
    ap.add_argument("--out", type=Path, default=ROOT / "conformance" / "results" / "builds")
    args = ap.parse_args()
    expected = rules(args.expect) if args.expect else []
    base, sha = base_build(args.base)
    with tempfile.TemporaryDirectory() as tmp:
        top = Path(tmp)
        digest.laid_out(top)
        todo = fixtures()
        if args.mutants:
            todo += mutants(top, args.mutants, args.seed)
        if args.public:
            todo += public()
        todo = [r for r in todo if args.only in r["input"]]
        pairs: queue.Queue[tuple[Worker, Worker]] = queue.Queue()
        for _ in range(args.jobs):
            pairs.put((Worker(base / ".venv" / "bin" / "python", base, top, args.timeout),
                       Worker(Path(sys.executable), ROOT, top, args.timeout)))

        def one(r: dict[str, Any]) -> tuple[str, list[Difference], list[str], str | None]:
            pair = pairs.get()
            try:
                was, now = (w.ask(r) for w in pair)
            finally:
                pairs.put(pair)
            here = json.loads(now)
            found = [] if was == now and "unrecorded" not in here else compared(json.loads(was), here)
            return r["input"], found, report(r["input"], here), here["read"].get("error")

        print(f"{len(todo)} inputs, {sha[:9]} against this checkout", flush=True)
        failed, refused, tally, arrays = 0, Counter[str](), Counter[tuple[str, str]](), []
        with ThreadPoolExecutor(args.jobs) as pool:
            for name, found, lines, error in pool.map(one, todo):
                refused.update([error] if error else [])
                arrays += lines
                left = []
                for d in found:
                    covering = [r for r in expected if r.covers(name, d)]
                    for r in covering:
                        r.count += 1
                    if not covering:
                        left.append(d)
                        tally[d.part, d.change] += 1
                if left:
                    failed += 1
                    more = "" if args.all or len(left) == 1 else f"\n  and {len(left) - 1} more"
                    shown = "\n  ".join(d.show() for d in (left if args.all else left[:1]))
                    print(f"DIFFERS {name}\n  {shown}{more}", flush=True)
        while not pairs.empty():
            for w in pairs.get():
                w.close()
    args.out.mkdir(parents=True, exist_ok=True)
    header = "input\tprofile\twhat\tarray\tindex\treferences\tnote"
    (args.out / "arrays.tsv").write_text("\n".join([header, *arrays]) + "\n", encoding="utf-8")
    for r in expected:
        print(f"expected, {r.count}: {', '.join(r.parts)} {r.member} {'/'.join(r.change)} of {r.inputs}: {r.why}")
    unused = [r for r in expected if not r.count and not args.only]
    for (part, change), n in sorted(tally.items()):
        print(f"{n} unexpected: {part} {change}")
    print(f"refused here: {', '.join(f'{n} {e}' for e, n in refused.most_common()) or 'none'}")
    print(f"{len(todo)} inputs, {failed} with an unexpected difference, "
          f"{len(unused)} expected differences that did not occur; arrays with no grid: {args.out / 'arrays.tsv'}")
    return 1 if failed or unused or not todo else 0


if __name__ == "__main__":
    sys.exit(main())
