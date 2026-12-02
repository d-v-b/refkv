"""A digest of what `refkv.zarrify.zarrify` makes of every input of the fixture corpus, checked
against a committed manifest, so that a change to an output shows in the change that makes it.

The Python and the browser implementations run one core, and most profiles have no independent
reference implementation (conformance/zarrify/HARNESS.md), so neither comparison sees a change to
how the core builds an output. This one does: the manifest of a fixture directory `<dir>`
(tools/paths.py's `manifest`: `formats/<dir>/conformance/manifest.jsonl`, or its group's beside
its format's) holds, for each of the directory's inputs, with and without checksums,
digests of the output's parts, or the error that refuses the input. A change that alters an output
alters the manifest, and its diff names the inputs and the parts.

The corpus is conformance/corpus.py's: every file of a fixture directory with the suffix of a
profile of the registry, and every store directory in a store profile's. An input is named by its
key, `<dir>/<path>`. A file is zarrified from the path `fixtures/<key>`, which is
then its source's URL, relative to a directory of its own whose `fixtures` holds a link to each
fixture directory, by its name; a store with `url=https://data.example/<key>`. So a manifest depends neither on
where the repository is nor on where it keeps its fixtures.

The manifest is one file per fixture directory, so that a change to one format's outputs edits only
that format's file. A line of it is one input's record, a JSON object:

- `input`: its key, a store's ending in `/`;
- `plain` and `checksums`: the result of each mode, either `{"error": <exception's name>,
  "message": ...}` or the digests of an output:
  - `profile`: the output's `format`;
  - `entries`: how many entries it has;
  - `layout`: its entries outside `refkv_source/`, each key with its value (bytes, or a
    reference's parts with their checksums);
  - `source`: its entries under `refkv_source/`, which reference the source's bytes
    (spec/conventions.md §8 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>);
  - `sources`: its source table;
  - `order`: its keys in the order the store holds them, which is the order `save_vzip` writes
    their values in;
  - `placement`: which entries a reader is given at open, which are compressed, and the page
    size;
  - `summary`: its summary, without the read planner's counts, which depend on timing.

  `checksums` holds only the members that differ from `plain`'s, where both are outputs, and is
  the string `"plain"` where the two results are equal (a refused input's).

    uv run python tools/digest.py            # check: exit 1 if any record differs
    uv run python tools/digest.py --update   # rewrite the manifests
    uv run python tools/digest.py --format npy [--update]  # one format's inputs and manifests alone
    uv run python tools/digest.py --keys formats/npy/fixtures/x.npy
                                                           # one input's entries, a line each, to
                                                           # diff between two checkouts

`just outputs-check` and `just outputs-update` run the first two, and CI's `outputs` job the check.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path, PurePosixPath
from typing import Any

import paths

ROOT = paths.ROOT


def group(name: str) -> str:
    """The manifest file an input's record is in: its fixture directory's."""
    return name.split("/", 1)[0]


def texts(recs: list[dict[str, Any]]) -> dict[str, str]:
    """Each manifest file's text, by fixture directory, its records in the order given."""
    out: dict[str, str] = {}
    for r in recs:
        g = group(r["input"])
        out[g] = out.get(g, "") + json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n"
    return out


def committed(dirs: set[str] | None = None) -> dict[str, str]:
    """The committed manifest files' texts, by fixture directory, or those of `dirs`."""
    return {d: p.read_text(encoding="utf-8") for d, p in paths.each("manifest").items() if dirs is None or d in dirs}
sys.path.insert(0, str(paths.CONFORMANCE))

import corpus  # noqa: E402

from refkv import ReferenceStore  # noqa: E402
from refkv.pb import Reference, parts  # noqa: E402
from refkv.zarrify import zarrify  # noqa: E402

FIXTURES = "fixtures"  # the directory of links to the fixture directories, by key (`laid_out`)
SOURCE = "refkv_source/"
MODES = ("plain", "checksums")
HEX = 12  # hex digits kept of each SHA-256


def digest(lines: list[str]) -> str:
    return hashlib.sha256("\n".join(lines).encode()).hexdigest()[:HEX]


def of_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()[:HEX]


def entry(key: str, value: bytes | Reference) -> str:
    """One entry as a line: its key, then `bytes` with their length and digest, or each part of
    its reference."""
    if isinstance(value, bytes):
        return f"{key}\tbytes {len(value)} {of_bytes(value)}"
    shown = []
    for p in parts(value):
        data = "-" if p.data is None else of_bytes(p.data)
        crc = "-" if p.crc32c is None else str(p.crc32c)
        shown.append(f"{p.source}:{p.offset}+{p.length} data={data} crc={crc}")
    return f"{key}\tref {' | '.join(shown)}"


def entries(store: ReferenceStore) -> list[str]:
    return [entry(k, store.mapping[k]) for k in sorted(store.mapping)]


def sources(store: ReferenceStore) -> list[str]:
    return [f"{i}\turl={s.url} key={s.key} data={'-' if s.data is None else of_bytes(s.data)} "
            f"size={s.size} etag={s.etag} modified_not_after={s.modified_not_after}"
            for i, s in enumerate(store.sources)]


def laid_out(top: Path) -> None:
    """Lay out the fixtures in the directory `top` by key: `top/fixtures/<dir>` a link to each
    fixture directory, so that `fixtures/<key>`, from `top`, is the input `key` wherever the
    repository keeps it."""
    (top / FIXTURES).mkdir()
    for d in paths.fixture_dirs():
        (top / FIXTURES / d).symlink_to(paths.of(d).fixtures, target_is_directory=True)


def location(name: str) -> tuple[str, str | None]:
    """The location, relative to the fixtures laid out by key (`laid_out`), and the `url=` an input
    of the corpus is zarrified with."""
    where = PurePosixPath(FIXTURES, name).as_posix()
    if name.endswith("/"):
        return f"{where}/", f"https://data.example/{name}"
    return where, None


def output(name: str, checksums: bool) -> ReferenceStore:
    where, url = location(name)
    return zarrify(where, url=url, checksums=checksums)


def result(name: str, checksums: bool) -> dict[str, Any]:
    try:
        store = output(name, checksums)
    except Exception as e:  # noqa: BLE001 (whatever refuses the input is its result)
        return {"error": type(e).__name__, "message": str(e)}
    lines = entries(store)
    summary = {k: v for k, v in store.info.items() if k != "planner"}
    return {
        "profile": store.info.get("format"),
        "entries": len(lines),
        "layout": digest([x for x in lines if not x.startswith(SOURCE)]),
        "source": digest([x for x in lines if x.startswith(SOURCE)]),
        "sources": digest(sources(store)),
        "order": digest(list(store.mapping)),
        "placement": digest([f"open {k}" for k in sorted(store.read_at_open)]
                            + [f"compressed {k}" for k in sorted(store.compressed)]
                            + [f"page_size {store.page_size}"]),
        "summary": digest([json.dumps(summary, sort_keys=True, ensure_ascii=False)]),
    }


def record(name: str) -> dict[str, Any]:
    plain, checked = result(name, False), result(name, True)
    if checked == plain:
        return {"input": name, "plain": plain, "checksums": "plain"}
    if "error" not in plain and "error" not in checked:
        checked = {k: v for k, v in checked.items() if plain.get(k) != v}
    return {"input": name, "plain": plain, "checksums": checked}


def expanded(rec: dict[str, Any], mode: str) -> dict[str, Any]:
    """A record's result for `mode`, whole."""
    plain, value = rec["plain"], rec[mode]
    if value == "plain":
        return plain
    if "error" in plain or "error" in value:
        return value
    return {**plain, **value}


def records(names: list[str], jobs: int) -> list[dict[str, Any]]:
    with ThreadPoolExecutor(jobs) as pool:
        return list(pool.map(record, names))


def inputs(dirs: set[str] | None = None) -> list[str]:
    """The corpus's inputs (conformance/corpus.py), or those of the fixture directories `dirs`."""
    return sorted(n for n in corpus.inputs() if dirs is None or group(n) in dirs)


def directories(p: str) -> set[str]:
    """The fixture directories of the format `p`: its own, and its groups'."""
    return {p} | {g for g, (f, _) in paths.GROUPS.items() if f == p}


def differences(was: dict[str, Any] | None, now: dict[str, Any] | None) -> list[str]:
    """What differs between an input's committed record and its record now, mode by mode."""
    if was is None:
        return ["not in the manifest"]
    if now is None:
        return ["in the manifest, but no longer an input of the corpus"]
    out = []
    for mode in MODES:
        a, b = expanded(was, mode), expanded(now, mode)
        if a == b:
            continue
        if "error" in a or "error" in b:
            out.append(f"{mode}: was {json.dumps(a, ensure_ascii=False)}, is {json.dumps(b, ensure_ascii=False)}")
        else:
            out.append(f"{mode}: {', '.join(k for k in sorted(a.keys() | b.keys()) if a.get(k) != b.get(k))}")
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--update", action="store_true", help="rewrite the manifest")
    ap.add_argument("--keys", metavar="INPUT", help="print one input's entries and sources, in both modes")
    ap.add_argument("--format", metavar="FORMAT", choices=paths.names(),
                    help="only one format's inputs and manifests, its groups' included")
    ap.add_argument("--jobs", type=int, default=8)
    args = ap.parse_args()
    if args.keys and args.format:
        ap.error("--keys names an input, whose format --format would repeat")
    os.chdir(ROOT)
    key = ""
    if args.keys:
        try:  # a fixture's path, relative to the root, or its key
            key = paths.fixture_key(Path(args.keys).absolute()) + ("/" if args.keys.endswith("/") else "")
        except ValueError:
            key = args.keys
    with tempfile.TemporaryDirectory() as top:
        laid_out(Path(top))
        os.chdir(top)  # a file's source URL is its path as given: `fixtures/<key>`, from `top`
        try:
            return run(args, key)
        finally:
            os.chdir(ROOT)


def run(args: argparse.Namespace, key: str) -> int:
    """`main`'s work, from the directory of the fixtures laid out by key; `key` the input of
    `--keys`."""
    if args.keys:
        for mode in MODES:
            store = output(key, mode == "checksums")
            print("\n".join(f"{mode}\t{x}" for x in sources(store) + entries(store)))
        return 0

    dirs = directories(args.format) if args.format else None
    have = committed(dirs)
    names = inputs(dirs)
    if dirs is not None and not names and not have:
        print(f"{args.format} has no inputs and no manifest", file=sys.stderr)
        return 2
    now = records(names, args.jobs)
    want = texts(now)
    if args.update:
        for stale in set(have) - set(want):
            paths.of(stale).manifest.unlink()
        for g, text in want.items():
            paths.of(g).manifest.parent.mkdir(parents=True, exist_ok=True)
            paths.of(g).manifest.write_text(text, encoding="utf-8")
        print(f"wrote {len(now)} records to {len(want)} manifests")
        return 0

    if have == want:
        print(f"{len(now)} inputs: every output is the manifest's")
        return 0
    was = {r["input"]: r for text in have.values() for r in map(json.loads, text.splitlines())}
    by_name = {r["input"]: r for r in now}
    changed = 0
    names = sorted(was.keys() | by_name.keys())
    for name in names:
        found = differences(was.get(name), by_name.get(name))
        if found:
            changed += 1
            print(f"{name}\n  " + "\n  ".join(found))
    print(f"\n{changed} of {len(names)} inputs differ from the manifests. If the change is "
          "meant, run `just outputs-update` (with the same `--format`, if any) and commit the manifest; "
          "`--keys INPUT` on two checkouts shows which entries changed.", file=sys.stderr)
    return 1

if __name__ == "__main__":
    sys.exit(main())
