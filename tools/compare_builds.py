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

**Faults.** A process that dies, an input that takes too long, and an exception that is no refusal of
the input (`refusal`, build_record.py) leave nothing to compare. Each is reported, and fails the run,
though both builds have it, and no rule covers it. A mutant that meets a known bug fails the run until
the bug is fixed; another `--seed` passes it by. A public input whose server failed
(compare.py's `unavailable`) and that neither build could read for an error of its own is not compared,
does not fail the run, and is listed; where one build read it, it is compared, and the difference is
worth a second run.

**Expected differences.** `--expect FILE` names a TOML file of the differences the change makes on
purpose, for a reviewer to read. Each rule has every one of these members:

    [[expected]]
    parts = ["forms"]                        # of PARTS (build_record.py says what each holds)
    member = ["**", "geometry"]              # the path in the part, a pattern for each member
    change = ["removed"]                     # of CHANGES
    inputs = ["czi/*", "mutants/czi/*"]      # patterns of the inputs' names; a mutant's and a public
                                             # input's begin `mutants/` and `public/`
    why = "its stored arrays state it (PR 4)"

In `member`, `**` is any number of members, at least one, and any other pattern is one member: an IR
element's path, slashes and all, is one. `[]` is a whole part: one that one side lacks, or that is
refused on one side. In a pattern, `*` is any text and `?` any character. A difference no rule covers
fails the run, and so does a rule one of whose `parts` covers none, unless `--only` leaves inputs out. A
change is of the members that differ; `reordered` is an object whose members both sides have in
another order, and `changed` text whose members are the same is written otherwise.

It writes `arrays.tsv` to `--out` (default conformance/results/builds), from this checkout's build:
each stored array with no grid, and each input with an `undescribed` mark. An array that fell back at
a limit looks like one whose storage is not modeled, so an input with an output of over 500,000
references is marked as a candidate, not as a fallback.

It prints the unexpected differences' counts, by format, part and change, then each input's first (all
with `--all`), and how many inputs this checkout's build refused, by part and exception. Exits with status 1 if
a difference is not expected, there is a fault, a rule covers none, or there is no input.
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
from collections.abc import Callable, Iterator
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
CHANGES = ("added", "removed", "changed", "reordered")
PARTS = ("read", "sources", "elements", "shared", "forms", "form_text", "stored", "chunk_map", "stored_array",
         "description", *(f"output.{v}" for v in VARIANTS))
FAULTS = "faults"  # the part no rule covers
START = 120  # seconds a process may take to import refkv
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
        timer = threading.Timer(START, p.kill)
        timer.start()
        line = p.stdout.readline()
        timer.cancel()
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
            if late.is_set():  # it answered as it was ended: the next input needs another
                p.wait()
                self.process = None
            return line
        p.kill()
        status = p.wait()
        self.process = None
        how = "timeout" if late.is_set() else f"its process ended with status {status}"
        return json.dumps({FAULTS: [["read", "died", how]]}) + "\n"

    def close(self) -> None:
        if self.process is not None:
            self.process.kill()
            self.process.wait()


# ---------------------------------------------------------------- differences


@dataclass(frozen=True)
class Difference:
    part: str
    member: tuple[str, ...]
    change: str  # of CHANGES
    was: Any
    now: Any

    def show(self) -> str:
        def short(v: object) -> str:
            s = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False)
            return s if len(s) <= 400 else f"{s[:400]}... ({len(s)} characters)"

        sides = [f"\n    base: {short(self.was)}"] if self.change != "added" else []
        sides += [f"\n    here: {short(self.now)}"] if self.change != "removed" else []
        return f"{self.part} {json.dumps(self.member, ensure_ascii=False)} {self.change}{''.join(sides)}"


def _document(v: object) -> Any:
    """The value of a string that is a JSON object or array; None for another."""
    if not isinstance(v, str) or v.lstrip()[:1] not in ("{", "["):
        return None
    try:
        return json.loads(v)
    except ValueError:
        return None


def _compact(text: str, value: object) -> bool:
    """Whether a JSON text is its value as Python writes it with no space."""
    return text == json.dumps(value, separators=(",", ":"), ensure_ascii=False)


def differences(part: str, was: object, now: object, at: tuple[str, ...] = ()) -> Iterator[Difference]:
    """The members of `part` that differ, each at the deepest path both sides have, and the objects whose
    common members are in another order. A JSON document held as text is compared as its value, and
    as text unless both sides are as Python writes them with no space, so that the value says all of
    the text. Values are compared as JSON writes them, so that `1`, `1.0` and `true` differ, and `0.0`
    and `-0.0`, and a NaN does not differ from itself."""
    if isinstance(was, dict) and isinstance(now, dict):
        for k in [*was, *(k for k in now if k not in was)]:
            if k not in now:
                yield Difference(part, (*at, k), "removed", was[k], None)
            elif k not in was:
                yield Difference(part, (*at, k), "added", None, now[k])
            else:
                yield from differences(part, was[k], now[k], (*at, k))
        a, b = [k for k in was if k in now], [k for k in now if k in was]
        if a != b:
            yield Difference(part, at, "reordered", a, b)
    elif isinstance(was, list) and isinstance(now, list):
        n = min(len(was), len(now))
        for k in range(n):
            yield from differences(part, was[k], now[k], (*at, str(k)))
        yield from (Difference(part, (*at, str(k)), "removed", was[k], None) for k in range(n, len(was)))
        yield from (Difference(part, (*at, str(k)), "added", None, now[k]) for k in range(n, len(now)))
    elif json.dumps(was) != json.dumps(now):
        a, b = _document(was), _document(now)
        found = [] if a is None or b is None else list(differences(part, a, b, at))
        yield from found
        if not found or not (_compact(str(was), a) and _compact(str(now), b)):
            yield Difference(part, at, "changed", was, now)


def compared(was: str, now: str) -> list[Difference]:
    """The differences of two records of an input, each a line of JSON, part by part; and their faults,
    though they are the same."""
    a, b = json.loads(was), json.loads(now)
    out = []
    if FAULTS in a or FAULTS in b:
        out.append(Difference(FAULTS, (), "changed", a.pop(FAULTS, []), b.pop(FAULTS, [])))
    if a.keys() and b.keys():  # a process that died gave no part
        for part in [*a, *(p for p in b if p not in a)]:
            if part not in b or part not in a:
                out.append(Difference(part, (), "added" if part in b else "removed", a.get(part), b.get(part)))
            elif refused(a[part]) != refused(b[part]):
                out.append(Difference(part, (), "changed", a[part], b[part]))
            else:
                out += differences(part, a[part], b[part])
    if was != now and not out:
        out.append(Difference(FAULTS, (), "changed", was, now))  # nothing this names: never passed over
    return out


def refused(part: object) -> bool:
    """Whether a part of a record is its refusal (build_record.py)."""
    return isinstance(part, dict) and part.keys() == {"error", "message"}


def like(text: str, pattern: str) -> bool:
    """Whether `text` matches a pattern of `*` and `?` (a `[` is itself)."""
    return fnmatch.fnmatchcase(text, pattern.replace("[", "[[]"))


def matches(pattern: tuple[str, ...], member: tuple[str, ...]) -> bool:
    """Whether a rule's `member` covers a path: `**` is one member or more, any other pattern one."""
    if not pattern:
        return not member
    if not member:
        return False
    if pattern[0] == "**":
        return matches(pattern[1:], member[1:]) or matches(pattern, member[1:])
    return like(member[0], pattern[0]) and matches(pattern[1:], member[1:])


@dataclass
class Rule:
    """A difference the change makes on purpose; `count` is how many it covered, by part."""

    parts: list[str]
    member: list[str]
    change: list[str]
    inputs: list[str]
    why: str
    count: Counter[str] = field(default_factory=Counter)

    def covers(self, name: str, d: Difference) -> bool:
        return (d.part in self.parts and d.change in self.change
                and any(like(name, i) for i in self.inputs) and matches(tuple(self.member), d.member))


def rules(path: Path) -> list[Rule]:
    """The rules of a file of expected differences; ValueError for one not in its form."""
    doc = tomllib.loads(path.read_text(encoding="utf-8"))
    if set(doc) - {"expected"}:
        raise ValueError(f"{path}: holds {', '.join(sorted(set(doc) - {'expected'}))}, not only [[expected]]")
    out = []
    for k, r in enumerate(doc.get("expected", [])):
        if set(r) != RULE or not str(r["why"]).strip():
            raise ValueError(f"{path}: rule {k + 1} must have {', '.join(sorted(RULE))}, and no other member")
        for name, known in (("parts", PARTS), ("member", None), ("change", CHANGES), ("inputs", None)):
            listed = isinstance(r[name], list) and all(isinstance(x, str) for x in r[name])
            if not listed or (known is not None and (not r[name] or set(r[name]) - set(known))):
                raise ValueError(f"{path}: rule {k + 1}: `{name}` is a list"
                                 + (f" of {', '.join(known)}" if known is not None else ""))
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


def public() -> tuple[list[dict[str, Any]], Callable[[str], str | None]]:
    """The public corpus, through the caching proxy that compare.py reads it through (but its `py-only`
    inputs, too large for a browser), and why the proxy could not read the input it serves at a URL, if
    it could not."""
    import compare  # noqa: PLC0415 (it imports the frozen reference, which no other input needs)
    proxy = compare.Proxy(paths.fixture_tree(), Path("/tmp/vzip-proxy-cache"))  # noqa: S108 (compare.py's)
    os.environ["HF_ENDPOINT"] = proxy.hub_endpoint  # the workers inherit it
    todo = [request(f"public/{name}", where, None, public=True)
            for name, where, *_ in compare.corpus(proxy, paths.fixture_tree(), False, False)
            if not name.startswith("fixture-")]
    return todo, proxy.unavailable


# ---------------------------------------------------------------- the run


def kind(name: str) -> str:
    """The fixture directory an input's name gives, a mutant's without `mutants/`; `public`."""
    return name.removeprefix(f"{MUTANTS}/").split("/", 1)[0]


def unread(record: dict[str, Any]) -> bool:
    """Whether a build could not read an input for an exception of its own: no refusal, and no process
    that died or was late."""
    return any(part == "read" and e != "died" for part, e, _ in record.get(FAULTS, []))


def report(name: str, now: dict[str, Any]) -> list[str]:
    """The lines of arrays.tsv for an input: its arrays with no grid, and its `undescribed` mark."""
    stored = now.get("stored")
    if not isinstance(stored, dict):
        return []
    entries = (now.get("output.plain") or {}).get("entries", {})
    references = sum(isinstance(v, list) for v in entries.values())
    profile = (now["read"] or {}).get("profile", "")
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
        unavailable: Callable[[str], str | None] = lambda _: None  # noqa: E731
        if args.public:
            more, unavailable = public()
            todo += more
        todo = [r for r in todo if args.only in r["input"]]
        pairs: queue.Queue[tuple[Worker, Worker]] = queue.Queue()
        for _ in range(args.jobs):
            pairs.put((Worker(base / ".venv" / "bin" / "python", base, top, args.timeout),
                       Worker(Path(sys.executable), ROOT, top, args.timeout)))

        def one(r: dict[str, Any]) -> tuple[str, list[Difference], list[str], list[tuple[str, str]], str | None]:
            pair = pairs.get()
            try:
                was, now = (w.ask(r) for w in pair)
            finally:
                pairs.put(pair)
            here = json.loads(now)
            why = unavailable(r["where"]) if r["private"] and unread(json.loads(was)) and unread(here) else None
            found = [] if why or (was == now and FAULTS not in here) else compared(was, now)
            return r["input"], found, report(r["input"], here), [
                (part, v["error"]) for part, v in here.items() if refused(v)], why

        print(f"{len(todo)} inputs, {sha[:9]} against this checkout", flush=True)
        same = subprocess.run(["git", "diff", "--quiet", sha, "--", "rust", "python/src"], cwd=ROOT, check=False)
        if same.returncode == 0:
            print("note: rust/ and python/src are the same in both, so this compares refkv with itself", flush=True)
        refusing, tally = Counter[tuple[str, str]](), Counter[tuple[str, str, str]]()
        arrays: list[str] = []
        skipped: list[str] = []
        differ: list[tuple[str, list[Difference]]] = []
        with ThreadPoolExecutor(args.jobs) as pool:
            for name, found, lines, refusals, why in pool.map(one, todo):
                if why is not None:
                    skipped.append(f"{name}: {why}")
                    continue
                refusing.update(refusals)
                arrays += lines
                left = []
                for d in found:
                    covering = [r for r in expected if r.covers(name, d)]
                    for r in covering:
                        r.count[d.part] += 1
                    if not covering:
                        left.append(d)
                        tally[kind(name), d.part, d.change] += 1
                if left:
                    differ.append((name, left))
        while not pairs.empty():
            for w in pairs.get():
                w.close()
    args.out.mkdir(parents=True, exist_ok=True)
    header = "input\tprofile\twhat\tarray\tindex\treferences\tnote"
    (args.out / "arrays.tsv").write_text("\n".join([header, *arrays]) + "\n", encoding="utf-8")
    for (fmt, part, change), n in sorted(tally.items()):
        print(f"{n} unexpected: {fmt} {part} {change}")
    for name, left in differ:
        shown = "\n  ".join(d.show() for d in (left if args.all else left[:1]))
        more_ = "" if args.all or len(left) == 1 else f"\n  and {len(left) - 1} more"
        print(f"DIFFERS {name}\n  {shown}{more_}")
    for line in skipped:
        print(f"UNAVAILABLE {line}")
    for r in expected:
        counts = ", ".join(f"{r.count[p]} {p}" for p in r.parts)
        print(f"expected, {counts}: {json.dumps(r.member)} {'/'.join(r.change)} of {', '.join(r.inputs)}: {r.why}")
    unused = [(r, p) for r in expected for p in r.parts if not r.count[p] and not args.only]
    for part, e in sorted(refusing):
        print(f"refused here, {refusing[part, e]}: {part} {e}")
    print(f"{len(todo)} inputs, {len(differ)} with an unexpected difference or a fault, {len(skipped)} unavailable, "
          f"{len(unused)} expected differences that did not occur; arrays with no grid: {args.out / 'arrays.tsv'}")
    return 1 if differ or unused or len(todo) == len(skipped) else 0


if __name__ == "__main__":
    sys.exit(main())
