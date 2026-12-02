"""Writes corrupted copies of the synthetic fixtures, to compare how
implementations treat malformed input (spec/zarrify.md §1.2
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>: rejected, never
crashed, and the same decision everywhere).

What is mutated, and how, comes from the registry (formats/<p>/profile.json, tools/profiles.py)
and the fixture directories (tools/paths.py), for every profile:

- A fixture file is a file of a fixture directory, outside its stores, whose name ends in one of
  its profile's `suffixes` (so a generator's expected arrays or a README beside the fixtures are
  not), from 2 bytes to 256 KiB. Each gets `count` mutants: a byte set to a random value near the
  start or end of the file (where headers, IFDs and chunk maps are), a byte anywhere, or a
  truncation. A mutant keeps its fixture's directory below the fixture directory, under
  `<out dir>/<p>/` (a group of a profile's inputs, `paths.GROUPS`, below `<out dir>/<p>/<group>/`),
  so that tools/compare.py's `entry_of` takes its profile from the directory, never from a suffix
  that two profiles share; its name is the fixture's with `.m<k>` before the suffix of the
  registry it ends in (`a.ome.tif`: `a.ome.m3.tif`; `a.nii.gz`: `a.m3.nii.gz`).
- A profile read with the files beside its input (its `store_run.form` is `always` or
  `on_demand`, spec/zarrify.md §1.8
  <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#18-files-read-as-stores>) gets each
  mutant as a unit instead: the directory `<name>.m<k>/` (`a.hdr.m3/`; its name ends in no suffix,
  so that it is not taken for a file), holding the fixture and the files and
  directories beside it that share its stem (its name up to the first dot) followed by `.`, `_`,
  `(`, `-` or a space, or whose stem is its own so followed (a header's data file, a set's other
  files, a `_<stem>_/` directory of companions), and those whose whole names a file of the unit holds,
  each under its own name, so that the names one file gives another still resolve. One file of
  the unit is mutated, the fixture half of the time. The other fixture files of a unit are inputs
  too.
- A synthetic store (a directory directly under the fixture directory of a profile whose kind is
  `store` or `both`) gets `count` mutants, copied to <out dir>/<p>/<name>.m<k>/, each with one
  change: a metadata document mutated as bytes, or as JSON (a member's value replaced by a value
  of another type or an edge value, or the member removed); a chunk object truncated, emptied,
  deleted or changed; an object deleted; or a stray metadata document added. A metadata document
  is an object whose name is one of the root keys of a profile's listed store run (`root_keys`:
  its `names`, or a name ending in its `suffix`), or whose bytes are a JSON object or array or an
  XML document. Every store gets mutants, those made to be rejected too.

The choices are seeded, so a run is reproducible.

Usage: python tools/mutate.py <out dir> [count] [seed]
"""

from __future__ import annotations

import json
import random
import re
import shutil
import sys
from pathlib import Path

import paths
import profiles

REGISTRY = {e["name"]: e for e in profiles.load()}
STORE_KINDS = ("store", "both")
# the store runs of a file read with the files beside it (tools/profiles.py's STORE_RUN_FORMS)
BESIDE = ("always", "on_demand")
MAX_SIZE = 256 * 1024
# the keys that choose a listed store's profile: the names, and the suffixes
ROOT_NAMES = sorted({n for _, keys in profiles.root_keys(list(REGISTRY.values())) for n in keys.get("names", [])})
ROOT_SUFFIXES = sorted({keys["suffix"] for _, keys in profiles.root_keys(list(REGISTRY.values())) if "suffix" in keys})
EDGE_VALUES = [None, -1, 0, 1, 2, 2**31, 2**53, 1.5, -0.0, 1e308, True, "", "x", "NaN", "raw", "gzip", "blosc",
               "uint8", "<u2", "|b1", "F", "/", [], [1], [0, 0], {}, {"type": "raw"}, {"id": "zlib"}]


def is_document(data: bytes) -> bool:
    """Whether `data` is a JSON object or array, or starts as an XML document."""
    start = data.lstrip()[:1]
    if start == b"<":
        return True
    if start not in (b"{", b"["):
        return False
    try:
        json.loads(data)
    except ValueError:
        return False
    return True


def is_metadata(p: Path) -> bool:
    return p.name in ROOT_NAMES or p.name.endswith(tuple(ROOT_SUFFIXES)) or is_document(p.read_bytes())


def suffix_of(name: str, entry: dict) -> str | None:
    """The longest of the registry entry's suffixes that `name` ends in; None for none."""
    found = [str(s) for s in entry["suffixes"] if name.endswith(s)]
    return max(found, key=len) if found else None


def mutate(data: bytes, rng: random.Random) -> bytes:
    kind = rng.random()
    if kind < 0.2:
        return data[: rng.randrange(len(data))]
    out = bytearray(data)
    if kind < 0.8:
        edge = min(len(data), 4096)
        i = rng.randrange(edge) if rng.random() < 0.5 else len(data) - 1 - rng.randrange(edge)
    else:
        i = rng.randrange(len(data))
    out[i] = rng.choice([0, 1, 0xFF, 0x80, rng.randrange(256), out[i] ^ (1 << rng.randrange(8))])
    return bytes(out)


def _paths(v, prefix=()):
    """Every (path, value) inside a JSON value."""
    yield prefix, v
    if isinstance(v, dict):
        for k, x in v.items():
            yield from _paths(x, (*prefix, k))
    elif isinstance(v, list):
        for i, x in enumerate(v):
            yield from _paths(x, (*prefix, i))


def mutate_json(data: bytes, rng: random.Random) -> bytes:
    try:
        doc = json.loads(data)
    except ValueError:
        return mutate(data, rng) if data else b"{"
    files = [p for p, _ in _paths(doc) if p]
    if not files:
        return json.dumps(rng.choice(EDGE_VALUES)).encode()
    path = rng.choice(files)
    parent = doc
    for k in path[:-1]:
        parent = parent[k]
    if rng.random() < 0.25 and isinstance(parent, dict):
        del parent[path[-1]]
    elif rng.random() < 0.15 and isinstance(parent, list):
        parent.pop(path[-1])
    else:
        parent[path[-1]] = rng.choice(EDGE_VALUES)
    return json.dumps(doc).encode()


def mutate_store(src: Path, dst: Path, rng: random.Random) -> None:
    shutil.copytree(src, dst)
    files = sorted(p for p in dst.rglob("*") if p.is_file())
    meta = [p for p in files if is_metadata(p)]
    chunks = [p for p in files if p not in meta]
    kind = rng.random()
    if meta and kind < 0.3:
        f = rng.choice(meta)
        f.write_bytes(mutate_json(f.read_bytes(), rng))
    elif meta and kind < 0.5:
        f = rng.choice(meta)
        data = f.read_bytes()
        f.write_bytes(mutate(data, rng) if data else b"\xff")
    elif chunks and kind < 0.75:
        f = rng.choice(chunks)
        data = f.read_bytes()
        choice = rng.random()
        if choice < 0.3:
            f.write_bytes(data[: rng.randrange(len(data) + 1)])
        elif choice < 0.5:
            f.unlink()
        else:
            f.write_bytes(mutate(data, rng) if data else b"x")
    elif files and kind < 0.88:
        rng.choice(files).unlink()
    else:
        dirs = [dst, *sorted(p for p in dst.rglob("*") if p.is_dir())]
        d = rng.choice(dirs)
        name = rng.choice((*ROOT_NAMES, "0", "0.0", "0/0"))
        target = d / name
        try:
            target.parent.mkdir(parents=True, exist_ok=True)
        except (FileExistsError, NotADirectoryError):
            return
        if not target.exists():  # empty, a bare document, or a copy of one of the store's own documents
            target.write_bytes(rng.choice([b"", b"{}", b"x", *([rng.choice(meta).read_bytes()] if meta else [])]))


def stem(name: str) -> str:
    """A name up to its first dot (after a leading `_`)."""
    return name.lstrip("_").partition(".")[0]


def _follows(name: str, s: str) -> bool:
    """Whether `name`, less a leading `_`, is the stem `s` alone or followed by a separator."""
    return re.fullmatch(rf"{re.escape(s)}([._( -].*)?", name.lstrip("_")) is not None


def names(data: bytes, name: str) -> bool:
    """Whether `data` holds `name`, in UTF-8 or UTF-16LE, as a whole name: with no character of a
    name before it (`4.xlcf` is not in `14.xlcf`) but a separator written percent-encoded
    (`.%5C11.xlcf`), nor after it but a dot. (A name right after a byte of binary data that reads
    as a character of a name, such as a length, is missed.)"""
    for encoding, width in (("utf-8", 1), ("utf-16-le", 2)):
        try:
            needle = name.encode(encoding)
        except UnicodeEncodeError:
            continue
        if needle not in data:
            continue
        for m in re.finditer(re.escape(needle), data):
            before = data[max(m.start() - 3 * width, m.start() % width):m.start()].decode(encoding, "replace")
            after = data[m.end():m.end() + width].decode(encoding, "replace")
            separated = re.fullmatch(r"%(5c|2f)", before, re.IGNORECASE) or not re.fullmatch(r"[\w.-]", before[-1:])
            if separated and not re.fullmatch(r"[\w-]", after):
                return True
    return False


def companions(fixture: Path) -> list[Path]:
    """The files and directories beside `fixture` that its stem names, or whose stem names it, and
    those whose names a file of the unit holds as whole names (`names`), and so on: a set's other
    files, or documents that name one another, whatever their names."""
    beside = [p for p in fixture.parent.iterdir() if p != fixture and not p.is_symlink()]
    s = stem(fixture.name)
    unit = {p for p in beside if _follows(p.name, s) or _follows(fixture.name, stem(p.name))}
    todo = [fixture, *unit]
    while todo:
        f = todo.pop()
        if not f.is_file():
            continue
        data = f.read_bytes()
        for p in beside:
            if p not in unit and names(data, p.name):
                unit.add(p)
                todo.append(p)
    return sorted(unit)


def mutate_unit(fixture: Path, companions: list[Path], dst: Path, rng: random.Random) -> None:
    """Copy `fixture` and its companions into the directory `dst`, and mutate one file there."""
    dst.mkdir(parents=True)
    for p in [fixture, *companions]:
        (shutil.copytree if p.is_dir() else shutil.copyfile)(p, dst / p.name)
    files = sorted(p for p in dst.rglob("*") if p.is_file() and p.stat().st_size > 0)
    target = dst / fixture.name if rng.random() < 0.5 or not files else rng.choice(files)
    target.write_bytes(mutate(target.read_bytes(), rng))


def fixtures() -> tuple[list[tuple[str, str, Path]], list[tuple[str, Path]]]:
    """The fixture files, as (profile, fixture directory's name, path), and the stores, as (profile,
    path)."""
    files, stores = [], []
    for d in paths.fixture_dirs():
        p = paths.GROUPS[d][0] if d in paths.GROUPS else d
        e = REGISTRY.get(p)
        if e is None:
            continue
        root = paths.of(d).fixtures
        own = sorted(x for x in root.iterdir() if x.is_dir() and not x.is_symlink()) if e["kind"] in STORE_KINDS else []
        stores += [(p, s) for s in own]
        files += [(p, d, f) for f in sorted(root.rglob("*"))
                  if f.is_file() and not f.is_symlink() and suffix_of(f.name, e) is not None
                  and not any(f.is_relative_to(s) for s in own) and 2 <= f.stat().st_size <= MAX_SIZE]
    return files, stores


def main(argv: list[str]) -> int:
    out = Path(argv[0])
    count = int(argv[1]) if len(argv) > 1 else 10
    rng = random.Random(int(argv[2]) if len(argv) > 2 else 0)
    out.mkdir(parents=True, exist_ok=True)
    files, stores = fixtures()
    for p, d, f in files:
        e = REGISTRY[p]
        rel = f.relative_to(paths.of(d).fixtures)
        here = out / p / (d if d != p else "") / rel.parent
        here.mkdir(parents=True, exist_ok=True)
        suffix = suffix_of(f.name, e)
        assert suffix is not None
        base = f.name[: -len(suffix)]
        beside = isinstance(e["store_run"], dict) and e["store_run"]["form"] in BESIDE
        near = companions(f) if beside else []
        data = f.read_bytes()
        for k in range(count):
            if beside:
                mutate_unit(f, near, here / f"{f.name}.m{k}", rng)
            else:
                (here / f"{base}.m{k}{suffix}").write_bytes(mutate(data, rng))
    for p, s in stores:
        for k in range(count):
            mutate_store(s, out / p / f"{s.name}.m{k}", rng)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
