"""Compares two builds of refkv, input by input: that of a commit, and this checkout's.

    just compare-builds $(git merge-base HEAD origin/main)                        # every fixture
    just compare-builds $(git merge-base HEAD origin/main) --mutants 4 --seed 0   # and mutants of each

For a change that should alter nothing of what refkv makes of an input, or only what it lists. Each
build dumps every input (tools/build_dump.py says what a dump holds), and the two dumps are diffed
field by field: a **field** is `<section>.<member>`, as `forms.geometry`; `<section>` alone for a key of it (an
element, an array, an entry) that one build does not have; or `<section> order` for the order of a
key's members.

A run passes only if all of these hold, and prints what failed otherwise:

- each build dumped every input, in order. A process that ends early (an exception that is no
  rejection of the input, a crash) leaves inputs with no dump. `--timeout` ends the processes of a
  build that takes longer;
- each format (an input's fixture directory) has an input whose output each build wrote (unless
  `--only` is given);
- every difference is expected, and every expected difference occurred (unless `--only` is given).

It prints the inputs, the dumps of each build and the outputs each wrote, by format.

**Expected differences.** `--expect FILE` names a TOML file of the differences the change makes on
purpose, for a reviewer to read. Each rule has every one of these members:

    [[expected]]
    field = "forms.geometry"
    change = "removed"           # "added", "removed" or "changed": of the member, or of the key
    inputs = ["czi"]             # fixture directories (their mutants too), or inputs by their names;
                                 # each must have the difference
    why = "its stored arrays state it (PR 4)"

The base build is made once per commit, in `$XDG_CACHE_HOME/refkv-builds/<sha>` (`~/.cache` by
default): the commit's files, with an environment of their own. Delete the directory at any time.
This checkout's build is the environment this runs in, so run it through `just compare-builds`, which
builds it.

It writes `arrays.tsv` to `--out` (default conformance/results/builds): each stored array of this
checkout's dumps with no grid.
"""

from __future__ import annotations

import argparse
import dataclasses
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
from collections import Counter
from collections.abc import Iterator
from dataclasses import dataclass
from itertools import zip_longest
from pathlib import Path
from typing import Any

import paths

ROOT = paths.ROOT
sys.path.insert(0, str(paths.CONFORMANCE))

import corpus  # noqa: E402
import digest  # noqa: E402
import mutate  # noqa: E402

DUMP = Path(__file__).with_name("build_dump.py")
MUTANTS = "mutants"  # the directory of the mutants, beside `fixtures`
CHANGES = ("added", "removed", "changed")
RULE = {"field", "change", "inputs", "why"}

type Input = tuple[str, str, str | None]  # its name, its location and the URL it is named by


def base_build(commit: str) -> Path:
    """The checkout of `commit` with its environment, built if it is not there."""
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
    return top


def dumps(python: Path, build: Path, top: Path, out: Path, jobs: int, timeout: float) -> list[str]:
    """Dump the inputs of `top/inputs.json` with the build `build`, whose Python is `python`, into
    `out/<k>` by `jobs` processes; what went wrong."""
    out.mkdir()
    env = {k: v for k, v in os.environ.items() if k != "PYTHONPATH"}
    running = []
    for k in range(jobs):
        log = (out / f"{k}.log").open("w+", encoding="utf-8")
        running.append((log, subprocess.Popen([python, DUMP, top / "inputs.json", out / str(k), str(k), str(jobs)],
                                              cwd=top, env=env, stdout=log, stderr=subprocess.STDOUT)))
    problems = []
    end = time.monotonic() + timeout
    for log, p in running:
        try:
            status = p.wait(max(0, end - time.monotonic()))
        except subprocess.TimeoutExpired:
            p.kill()
            status = p.wait()
        log.seek(0)
        first, _, rest = log.read().partition("\n")
        log.close()
        if not first or not Path(first).is_relative_to(build):
            problems.append(f"its refkv is {first or 'nowhere'}, not below {build}")
        if status:
            problems.append(f"a process ended with status {status}: {rest.strip()[-1500:]}")
    return problems


@dataclass(frozen=True)
class Difference:
    field: str
    change: str  # of CHANGES
    key: str
    was: Any
    now: Any


def differences(was: dict[str, Any], now: dict[str, Any]) -> Iterator[Difference]:
    """The differences of two dumps. Two values are the same when JSON writes them the same."""
    for section in [*was, *(s for s in now if s not in was)]:
        a, b = was.get(section, {}), now.get(section, {})
        for key in [*a, *(k for k in b if k not in a)]:
            if key not in a or key not in b:
                yield Difference(section, "removed" if key in a else "added", key, a.get(key), b.get(key))
                continue
            for m in [*a[key], *(m for m in b[key] if m not in a[key])]:
                x, y = a[key].get(m), b[key].get(m)
                if m not in a[key] or m not in b[key]:
                    yield Difference(f"{section}.{m}", "removed" if m in a[key] else "added", key, x, y)
                elif json.dumps(x) != json.dumps(y):
                    yield Difference(f"{section}.{m}", "changed", key, x, y)
            orders = [m for m in a[key] if m in b[key]], [m for m in b[key] if m in a[key]]
            if orders[0] != orders[1]:
                yield Difference(f"{section} order", "changed", key, *orders)


def show(d: Difference) -> str:
    """A difference, its two sides from a little before where they part."""
    a, b = (v if isinstance(v, str) else json.dumps(v, ensure_ascii=False) for v in (d.was, d.now))
    at = max(0, len(os.path.commonprefix([a, b])) - 40)  # noqa: RUF071 (texts, not paths)
    sides = [("base", a)] * (d.change != "added") + [("here", b)] * (d.change != "removed")
    return f"{d.field} {d.change} at {d.key!r}" + "".join(
        f"\n    {side}: {'...' if at else ''}{v[at:at + 300]}{'...' if len(v) > at + 300 else ''}" for side, v in sides)


def directory(name: str) -> str:
    """An input's format: its fixture directory, and a mutant's the one mutate.py writes it below (a
    group's mutants below its format's)."""
    return name.removeprefix(f"{MUTANTS}/").split("/", 1)[0]


@dataclass
class Rule:
    field: str
    change: str
    inputs: list[str]
    why: str
    count: Counter[str] = dataclasses.field(default_factory=Counter)  # the differences it covered, by `inputs`

    def covers(self, name: str, d: Difference) -> bool:
        """Whether it covers a difference, which it then counts."""
        found = [i for i in self.inputs if i in (name, directory(name))]
        if (d.field, d.change) != (self.field, self.change):
            return False
        self.count.update(found)
        return bool(found)


def rules(path: Path) -> list[Rule]:
    """The rules of a file of expected differences; ValueError for one not in its form."""
    doc = tomllib.loads(path.read_text(encoding="utf-8"))
    out = []
    for k, r in enumerate(doc.get("expected", [])):
        if set(r) != RULE or r["change"] not in CHANGES or not isinstance(r["inputs"], list) or not r["why"].strip():
            raise ValueError(f"{path}: rule {k + 1} is not {', '.join(sorted(RULE))}, as the module says")
        out.append(Rule(**r))
    if not out or set(doc) != {"expected"}:
        raise ValueError(f"{path} must hold [[expected]] rules, and nothing else")
    return out


def written(dump: dict[str, Any]) -> bool:
    """Whether the input's output was written: it was not rejected, reading it or writing it."""
    return "plain" in dump and "rejected" not in dump["plain"][""]


def compare(inputs: list[Input], base: Path, here: Path, jobs: int, expected: list[Rule],
            only: bool = False) -> tuple[list[str], list[str]]:
    """Compare the dumps of `base/<k>` and `here/<k>`: what fails the run, and arrays.tsv's lines."""
    failed: list[str] = []
    arrays: list[str] = []
    count: dict[str, Counter[str]] = {
        what: Counter() for what in ("inputs", "base", "here", "written, base", "written, here")}
    count["inputs"].update(directory(i[0]) for i in inputs)
    unexpected: Counter[str] = Counter()
    shown: list[str] = []
    for k in range(jobs):
        names = [i[0] for i in inputs[k::jobs]]
        with (base / str(k)).open(encoding="utf-8") as f, (here / str(k)).open(encoding="utf-8") as g:
            for name, a, b in zip_longest(names, f, g, fillvalue=""):
                (x, was), (y, now) = (json.loads(line) if line.endswith("\n") else ("", {}) for line in (a, b))
                fmt = directory(name or x or y)
                for side, of, dump in (("base", x, was), ("here", y, now)):
                    if of == name != "":
                        count[side][fmt] += 1
                        count[f"written, {side}"][fmt] += written(dump)
                    else:
                        failed.append(f"{side}: where the dump of {name} belongs is {of or 'nothing'}")
                if not x == y == name:
                    continue
                arrays += [f"{name}\t{n['path'] if n['path'] is not None else n['element']}\t{n['index']}"
                           for key, n in now.get("stored", {}).items() if key and n["grid"] is None]
                left = []
                for d in differences(was, now):
                    if not [r for r in expected if r.covers(name, d)]:
                        left.append(d)
                        unexpected[f"{fmt}: {d.field} {d.change}"] += 1
                if left:
                    shown.append(f"DIFFERS {name}, {len(left)} unexpected, the first:\n  {show(left[0])}")
    print("format: " + ", ".join(count))
    for fmt, n in sorted(count["inputs"].items()):
        got = [c[fmt] for c in count.values()]
        print(f"{fmt}: {', '.join(map(str, got))}")
        if not n == got[1] == got[2]:
            failed.append(f"{fmt}: {n} inputs, but {got[1]} dumps of the base and {got[2]} here")
        if not only and not (got[3] and got[4]):
            failed.append(f"{fmt}: a build writes no input's output")
    for what, n in sorted(unexpected.items()):
        failed.append(f"unexpected, {n}: {what}")
    for r in expected:
        for i in r.inputs:
            print(f"expected, {r.count[i]}: {r.field} {r.change} of {i}: {r.why}")
            if not r.count[i] and not only:
                failed.append(f"expected, but did not occur: {r.field} {r.change} of {i}")
    if not inputs:
        failed.append("no input")
    print("\n".join(shown))
    missing = [f for f in failed if "belongs is" in f]
    if len(missing) > 10:  # each is an input; the counts by format say how many
        failed = [*missing[:10], f"and {len(missing) - 10} more", *(f for f in failed if f not in set(missing))]
    return failed, arrays


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("base", help="the commit to compare with")
    ap.add_argument("--mutants", type=int, default=0, metavar="N", help="also N mutants of each fixture")
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--only", default="", help="only the inputs whose names hold this")
    ap.add_argument("--expect", type=Path, help="the expected differences, a TOML file")
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 4, help="processes at a time")
    ap.add_argument("--timeout", type=float, default=1800, help="seconds each build's dumps may take")
    ap.add_argument("--out", type=Path, default=ROOT / "conformance" / "results" / "builds")
    args = ap.parse_args()
    expected = rules(args.expect) if args.expect else []
    base = base_build(args.base)
    with tempfile.TemporaryDirectory() as tmp:
        top = Path(tmp)
        digest.laid_out(top)
        inputs: list[Input] = [(name, *digest.location(name)) for name in digest.inputs()]
        if args.mutants:
            mutate.main([str(top / MUTANTS), str(args.mutants), str(args.seed)])
            inputs += [(f"{MUTANTS}/{key}", f"{MUTANTS}/{key}",
                        f"https://data.example/{key}" if key.endswith("/") else None)
                       for key in corpus.inputs(paths.FixtureTree.under(top / MUTANTS))]
        inputs = [i for i in inputs if args.only in i[0]]
        (top / "inputs.json").write_text(json.dumps(inputs))
        failed = []
        for side, build, python in (("base", base, base / ".venv" / "bin" / "python"),
                                    ("here", ROOT, Path(sys.executable))):
            print(f"{side}: {len(inputs)} inputs, {build}", flush=True)
            failed += [f"{side}: {p}" for p in dumps(python, build, top, top / side, args.jobs, args.timeout)]
        found, arrays = compare(inputs, top / "base", top / "here", args.jobs, expected, bool(args.only))
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out / "arrays.tsv").write_text("\n".join(["input\tarray\tindex", *arrays]) + "\n", encoding="utf-8")
    for f in failed + found:
        print(f"FAILED {f}")
    print(f"{len(inputs)} inputs: {'FAILED' if failed or found else 'no unexpected difference'}")
    return 1 if failed or found else 0


if __name__ == "__main__":
    sys.exit(main())
