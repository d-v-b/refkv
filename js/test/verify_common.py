"""What the js/test/<format>/verify.py scripts share: the reader policy their archives are opened
under, the loop that zarrifies each fixture with the browser code under Node and checks it, and the
check of the references to the source's bytes every archive holds under `refkv_source`
(spec/zarrify.md §1.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>,
**The source's bytes**).

A script imports it once `js/test` is on `sys.path`:

    sys.path.insert(0, str(HERE.parent))
    from verify_common import LOOPBACK_SOURCES, run, serve  # noqa: E402

and its `main` is the inputs, the check of an accepted one, and how to read them:

    paths = sorted(fixtures.glob("*.mrc"))
    return run(paths, lambda path, out, _: problems_of(path, out), url=serve(paths), width=40)
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from collections.abc import Callable, Iterable, Mapping
from pathlib import Path
from urllib.parse import unquote, urlsplit

import tifffile
import zarr
from zarr.core.metadata import ArrayV3Metadata

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "conformance" / "vzip"))
from http_server import Server  # noqa: E402

from refkv.pb import Concat, Range  # noqa: E402
from refkv.policy import Policy  # noqa: E402
from refkv.reader import RangeRequest  # noqa: E402
from refkv.vzip.store import VZipStore  # noqa: E402

# The sources are served on 127.0.0.1, which spec §6.7
# <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 3 refuses by
# default.
LOOPBACK_SOURCES = Policy(allow_private_hosts=True)
# The local files the TIFF, QPTIFF and NDPI scripts zarrify by their file: URLs.
FILE_SOURCES = Policy(schemes=frozenset({"file"}))
# The browser code under Node (js/conformance/zarrify.ts), allowed to read 127.0.0.1.
WEB = ["node", str(ROOT / "js" / "conformance" / "zarrify.ts"), "--allow-private-hosts"]

# What a check gives: the problems of an accepted input (none: it passed), or the problems and a
# note to print beside the verdict.
Check = Callable[[Path, Path, subprocess.CompletedProcess], "list | tuple[list, str]"]


# The key of a file input's bytes, and the prefix of a store's objects no other entry references
# whole (rust/refkv-core/src/run/source.rs).
SOURCE_FILE = "refkv_source/file"
OBJECTS = "refkv_source/objects/"
# The most bytes of the source one comparison reads through the archive.
BLOCK = 1 << 26


def object_key(key: str) -> str:
    """The archive's key of a store's object `key` under `refkv_source/objects/`: `~` appended to a
    last segment that is `zarr.json`, `.zarray` or `.zgroup` followed by any number of `~`, so that
    no Zarr reader opens a node there (spec/zarrify/zarr2.md §5
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#5-other-objects>)."""
    base = key.rsplit("/", 1)[-1].rstrip("~")
    return f"{OBJECTS}{key}{'~' if base in ('zarr.json', '.zarray', '.zgroup') else ''}"


def _ranges(store: VZipStore, key: str) -> tuple[Range, ...] | None:
    """The ranges of the reference at `key`, or None when it is not a reference."""
    value = store.value(key)
    if isinstance(value, Concat):
        return value.parts
    return (value,) if isinstance(value, Range) else None


def _path(store: VZipStore, r: Range) -> str | None:
    """The decoded URL path of the url source a range reads, or None for another source."""
    if r.data is not None or r.source >= len(store.sources):
        return None
    url = store.sources[r.source].url
    # a leading `/` for a relative URL too, so that `/<key>` ends the path of the object `key`
    return None if url is None else "/" + unquote(urlsplit(url).path).lstrip("/")


def _declared(store: VZipStore, key: str) -> dict:
    """The `refkv_zarrified` attributes of the node document at `key`: empty when there are none."""
    raw = store.get(key)
    return (json.loads(raw) if raw is not None else {}).get("attributes", {}).get("refkv_zarrified", {})


def _same_bytes(store: VZipStore, key: str, path: Path, size: int) -> bool:
    """Whether the value at `key` is the file at `path`, of `size` bytes, read block by block."""
    with open(path, "rb") as f:
        for start in range(0, size, BLOCK):
            end = min(size, start + BLOCK)
            if store.get(key, RangeRequest(start, end)) != f.read(end - start):
                return False
    return True


def source_problems(archive: Path, source: Path, name: str | None = None,
                    policy: Policy = LOOPBACK_SOURCES) -> list[str]:
    """[] when the archive references the whole of the file `source`, else what is wrong: its entry
    `refkv_source/file` is one range, from offset 0 and of the file's size, of the url source that
    names the file (by `name`, the file's own by default: the last segment of the URL it was
    zarrified from), and reads as the file byte for byte, read under `policy`; and the root's
    `source` records the file's size."""
    size = source.stat().st_size
    name = source.name if name is None else name
    store = VZipStore(str(archive), policy=policy)
    problems = []
    got = _declared(store, "zarr.json").get("source", {}).get("size")
    if got != size:
        problems.append(f"the root's source.size is {got}, not the file's {size}")
    ranges = _ranges(store, SOURCE_FILE)
    if size == 0:
        return problems if ranges is None else [*problems, f"{SOURCE_FILE} of an empty file"]
    if ranges is None or len(ranges) != 1:
        return [*problems, f"{SOURCE_FILE} is not one range: {ranges}"]
    r = ranges[0]
    path = _path(store, r)
    if path is None or not path.endswith("/" + name) or (r.offset, r.length) != (0, size):
        return [*problems, f"{SOURCE_FILE} is {r} of {path}, not the whole of {name}"]
    if not _same_bytes(store, SOURCE_FILE, source, size):
        problems.append(f"{SOURCE_FILE} does not read as {source.name}")
    return problems


def store_source_problems(archive: Path, objects: Mapping[str, Path], *, ignored: Iterable[str] = (),
                          empty_dirs: Iterable[str] = ()) -> list[str]:
    """[] when the archive references each object of a store, `objects` (each key's file), else
    what is wrong: an object that is not empty is referenced whole by a range of an entry's
    reference (at `refkv_source/objects/`, `object_key`, or elsewhere), and an entry under
    `refkv_source/objects/` reads as its object byte for byte; the keys of the empty objects, the
    keys the listing ignored (`ignored`) and a SAFE product's empty directories (`empty_dirs`) are
    those `refkv_source`'s source metadata lists, under the root's profile."""
    store = VZipStore(str(archive), policy=LOOPBACK_SOURCES)
    problems = []
    whole: set[tuple[str, int]] = set()  # (URL path, length) of each range from offset 0 of a reference
    for key in store.list():
        for r in _ranges(store, key) or ():
            path = _path(store, r) if r.offset == 0 else None
            if path is not None:
                whole.add((path, r.length))
    sizes = {k: f.stat().st_size for k, f in objects.items()}
    for k, n in sorted(sizes.items()):
        if n and not any(p.endswith("/" + k) and length == n for p, length in whole):
            problems.append(f"{k}: no entry references the whole object")
    for key in store.list(OBJECTS):
        k = key.removeprefix(OBJECTS)
        k = k[:-1] if k.rsplit("/", 1)[-1].rstrip("~") in ("zarr.json", ".zarray", ".zgroup") else k
        if object_key(k) != key or k not in objects:
            problems.append(f"{key}: not the key of an object of the store")
        elif not _same_bytes(store, key, objects[k], sizes[k]):
            problems.append(f"{key}: does not read as the object {k}")
    own = _declared(store, "refkv_source/zarr.json").get(_declared(store, "zarr.json").get("profile"), {})
    for member, keys in [("empty_dirs", empty_dirs), ("empty", [k for k, n in sizes.items() if n == 0]),
                         ("ignored", ignored)]:
        want = sorted(keys, key=str.encode)
        if own.get(member, []) != want:
            problems.append(f"refkv_source lists {member} {own.get(member)}, not {want}")
    return problems


def store_objects(root: Path) -> dict[str, Path]:
    """The objects of a store's directory `root`: each file's key, relative with `/`."""
    return {p.relative_to(root).as_posix(): p for p in sorted(root.rglob("*")) if p.is_file()}


def serve(paths: Iterable[Path]) -> Callable[[Path], str]:
    """The URL of each file of `paths` on a local HTTP server, one server per directory."""
    servers: dict[Path, Server] = {}

    def url(path: Path) -> str:
        server = servers.get(path.parent)
        if server is None:
            server = servers[path.parent] = Server(path.parent)
        return server.base + path.name

    for path in paths:
        url(path)
    return url


def metadata_v3(arr: zarr.Array) -> ArrayV3Metadata:
    """The metadata of an array of an archive, which the verifiers open as Zarr v3 (its
    dimension names, its codecs)."""
    if not isinstance(arr.metadata, ArrayV3Metadata):
        raise TypeError(f"{arr.path}: expected Zarr v3 metadata, got {type(arr.metadata).__name__}")
    return arr.metadata


def tiff_page(page: object) -> tifffile.TiffPage:
    """A page of tifffile's `pages`, which it types as a TiffFrame too (it gives frames only under
    `useframes`)."""
    if not isinstance(page, tifffile.TiffPage):
        raise TypeError(f"expected a TiffPage, got {type(page).__name__}")
    return page


def rejected_by_name(name: str) -> bool:
    """Whether a fixture is one the profile must reject: its name says so (`<format>_reject_*`,
    conformance/zarrify/HARNESS.md)."""
    return "reject" in name


def run(inputs: Iterable[Path], check: Check, *, url: Callable[[Path], str],
        rejected: Callable[[str], bool] = rejected_by_name, command: list[str] | None = None,
        width: int = 44, failure_tail: int = 300) -> int:
    """Zarrifies each input (a file, or a store's directory) at `url(input)` with `command`
    (the browser code under Node, by default) into an archive in a temporary directory of its
    own; an input `rejected` by its name must be rejected (exit status 3, no archive), any other
    accepted, and then `check(input, archive, process)` must give no problems. Prints a line
    per input and the failure count; returns the exit status (1 when any failed)."""
    failures = 0
    for item in inputs:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / f"{item.stem if item.is_file() else item.name}.vzip"
            p = subprocess.run([*(command or WEB), url(item), str(out)], capture_output=True, text=True, check=False)
            label = f"{item.name:{width}s}"
            if rejected(item.name):
                ok = p.returncode == 3 and not out.exists()
                failures += not ok
                print(f"{label} {'rejected: ' + p.stderr.strip()[-90:] if ok else 'NOT REJECTED ' + p.stderr[-200:]}")
                continue
            if p.returncode:
                failures += 1
                print(f"{label} FAILED: {p.stderr.strip()[-failure_tail:]}")
                continue
            result = check(item, out, p)
            problems, note = result if isinstance(result, tuple) else (result, "")
            failures += bool(problems)
            print(f"{label} {problems or 'ok'}{' ' + note if note else ''}")
    print(f"\n{failures} failures")
    return 1 if failures else 0
