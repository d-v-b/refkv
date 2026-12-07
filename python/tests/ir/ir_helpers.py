"""Helpers shared by the IR test modules (a plain module, named apart from python/tests/helpers.py:
both directories are on sys.path)."""

import contextlib
import json
import sys
from collections.abc import Callable, Iterable
from pathlib import Path
from typing import Any
from urllib.parse import unquote, urlsplit

import numpy as np
import paths
import pytest
import tifffile
import zarr
from outputs import built_in, ir_of

import refkv.zarr
from refkv import _core
from refkv._narrow import JSON, at, integer, mapping, ndarray, sequence, string
from refkv.pb import Concat, Range
from refkv.policy import Policy
from refkv.vzip.store import VZipStore
from refkv.zarr import ZarrStore
from refkv.zarrify import Rejected, zarrify

# the frozen reference twins the IR is compared against (refkv_reference)
sys.path.insert(0, str(paths.REFERENCE))
# The frozen reference's digit strings of integers past 2^53 - 1, which the shipped code writes as
# exact JSON integers (compare.py's exact_integers).
from exact_integers import exact_integers
from refkv_reference import virtualize as reference  # the frozen reference
from refkv_reference.legacy import SOURCE_NODE as LEGACY_NODE
from refkv_reference.legacy import current_names  # a frozen twin's documents with the current names
from refkv_reference.revision import DICOM_REVISION, IMS_REVISION, REVISION_25
from refkv_reference.revision import REVISION as FROZEN

# The fixtures whose layout the profile changed after the freeze, which the frozen reference
# does not give (conformance/zarrify/REVISED.md, compare.py's REVISED).
from revised_fixtures import REVISED as REVISED  # noqa: PLC0414 (the test modules import it from here)

# The entry that references a file input's bytes whole (spec/zarrify.md §1.1
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>).
SOURCE_FILE = "refkv_source/file"


# the members a format's table of budgets (formats/<p>/tests/budgets.json) may have, which
# python/tests/ir/test_format_budgets.py describes
BUDGET_MEMBERS = frozenset({"about", "limits", "described", "tables", "layouts", "resource", "ir", "read_around"})


def nested_json(levels: int) -> object:
    """A JSON value of arrays nested `levels` deep, an object at the bottom."""
    value: object = {"bottom": 1}
    for _ in range(levels):
        value = [value]
    return value


def json_entry(mapping, key: str) -> Any:
    """The JSON document `key` of an output's `mapping`, which holds it as bytes."""
    value = dict(mapping)[key]
    assert isinstance(value, bytes), key
    return json.loads(value)


def budget_tables() -> dict[str, dict[str, Any]]:
    """Each format's table of budgets, by the format's name, refusing a member named twice at any
    level: json.loads would keep the last, and the cases of the others would go untested."""

    def unique(path: Path) -> Callable[[list[tuple[str, Any]]], dict[str, Any]]:
        def members(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
            out: dict[str, Any] = {}
            for key, value in pairs:
                if key in out:
                    raise ValueError(f"{path}: the member {key!r} is named twice")
                out[key] = value
            return out

        return members

    return {p: json.loads(t.read_text(), object_pairs_hook=unique(t)) for p, t in paths.each("budgets").items()}


def assert_references_the_file(out, data: bytes, tmp_path, name: str = "a.vzip") -> None:
    """`out` references `data`, the file it was made from, whole at `refkv_source/file` (one range
    of source 0), its root records the file's size, and its archive writes to `tmp_path / name`."""
    out.to_store().save_vzip(str(tmp_path / name))
    assert out.refs.get(SOURCE_FILE) == ([(0, len(data))] if data else None)
    root = json.loads(out.bytes_entries["zarr.json"])
    assert root["attributes"]["refkv_zarrified"]["source"]["size"] == len(data)


def unreferenced(out) -> list[str]:
    """The keys of the objects a store output's listing holds (`out.sizes`) that it neither
    references whole (a part ("object", key, 0, size) of some entry's reference) nor lists as empty
    (the member `empty` of `refkv_source`'s source metadata, under the root's profile; spec/zarrify.md
    §1.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>), in
    order of their keys."""
    whole = {(p[1], p[3]) for parts in out.refs.values() for p in parts
             if isinstance(p, tuple) and len(p) == 4 and p[0] == "object" and p[2] == 0}
    docs = {k: json.loads(v) for k, v in out.bytes_entries.items() if k in ("zarr.json", "refkv_source/zarr.json")}
    profile = docs.get("zarr.json", {}).get("attributes", {}).get("refkv_zarrified", {}).get("profile")
    own = docs.get("refkv_source/zarr.json", {}).get("attributes", {}).get("refkv_zarrified", {}).get(profile, {})
    empty = set(own.get("empty", []))
    return [k for k, n in sorted(out.sizes.items()) if (k not in empty if n == 0 else (k, n) not in whole)]


# The prefix of the entries that hold a store's objects no other entry references whole
# (rust/refkv-core/src/project/source.rs), and the names of a Zarr node's documents, which a last
# segment there is escaped from (formats/zarr2/spec.md §5
# <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#5-other-objects>).
OBJECTS = "refkv_source/objects/"
NODE_DOCUMENTS = ("zarr.json", ".zarray", ".zgroup")
# The policy an archive of a store zarrified from its directory is read under: its url sources are
# its objects' file: URLs.
FILE_SOURCES = Policy(schemes=frozenset({"file"}))


def object_key(key: str) -> str:
    """The entry of a store's object `key` under `refkv_source/objects/`: `~` appended to a last
    segment that is a node document's name followed by any number of `~`, so that no Zarr reader
    opens a node there (formats/zarr2/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#5-other-objects>)."""
    base = key.rsplit("/", 1)[-1].rstrip("~")
    return f"{OBJECTS}{key}{'~' if base in NODE_DOCUMENTS else ''}"


def store_source_problems(out, root: Path, tmp_path: Path, *, empty_dirs: Iterable[str] = ()) -> list[str]:
    """[] when `out`, the output of the store at the directory `root` zarrified from that
    directory, keeps the store's objects (spec/zarrify.md §1.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>,
    §1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), else what
    is wrong. Its archive, written to `tmp_path`, is read under FILE_SOURCES: each object that is
    not empty is referenced whole by a range of some entry's reference; each url source's size pin
    is its object's size; each entry under `refkv_source/objects/` is the `object_key` of an object
    and reads as it byte for byte; no Zarr node, of either version, opens at a directory under
    `refkv_source/objects/`; the keys of the empty objects and a SAFE product's empty directories
    (`empty_dirs`) are those `refkv_source`'s source metadata lists, under the root's profile, in
    the order of their UTF-8 bytes; and it lists no key the listing ignored (every file under
    `root` is an object of the store)."""
    archive = tmp_path / f"{root.name}.sources.vzip"
    out.to_store().save_vzip(str(archive))
    store = VZipStore(str(archive), policy=FILE_SOURCES)
    objects = {p.relative_to(root).as_posix(): p for p in sorted(root.rglob("*")) if p.is_file()}
    sizes = {k: f.stat().st_size for k, f in objects.items()}
    base = unquote(urlsplit(out.url).path).rstrip("/") + "/"  # the path of the store's own URL

    def key_of(url: str | None) -> str | None:
        """The key of the object a url source names, or None for a URL outside the store."""
        path = None if url is None else unquote(urlsplit(url).path)
        return path[len(base):] if path is not None and path.startswith(base) else None

    def ranges(key: str) -> tuple[Range, ...]:
        value = store.value(key)
        return value.parts if isinstance(value, Concat) else (value,) if isinstance(value, Range) else ()

    problems = []
    whole: set[tuple[str | None, int]] = set()  # (object key, length) of each source range from offset 0
    for key in store.list():
        for r in ranges(key):
            if r.data is None and r.offset == 0 and r.source < len(store.sources):
                whole.add((key_of(store.sources[r.source].url), r.length))
    problems += [f"{k}: no entry references the whole object" for k, n in sorted(sizes.items())
                 if n and (k, n) not in whole]
    # each url source of an object pins its size (spec/zarrify.md §1.4
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>)
    for s in store.sources:
        k = key_of(s.url)
        if k is not None and sizes.get(k) != s.size:
            problems.append(f"{k}: its url source pins {s.size} bytes, not {sizes.get(k)}")
    kept = store.list(OBJECTS)
    for key in kept:
        k = key.removeprefix(OBJECTS)
        k = k[:-1] if k.rsplit("/", 1)[-1].rstrip("~") in NODE_DOCUMENTS else k
        if object_key(k) != key or k not in objects:
            problems.append(f"{key}: not the entry of an object of the store")
        elif store.get(key) != objects[k].read_bytes():
            problems.append(f"{key}: does not read as the object {k}")
    hierarchy = refkv.zarr.open(str(archive), policy=FILE_SOURCES)
    for d in sorted({"/".join(n.split("/")[:i]) for n in kept for i in range(2, n.count("/") + 1)}):
        for fmt in (None, 2, 3):
            with contextlib.suppress(Exception):  # not a node, as it should be
                zarr.open(hierarchy, path=d, mode="r", zarr_format=fmt)
                problems.append(f"{d} opens as a Zarr node (zarr_format={fmt})")

    def declared(key: str) -> dict:
        raw = store.get(key)
        return (json.loads(raw) if raw is not None else {}).get("attributes", {}).get("refkv_zarrified", {})

    own = declared("refkv_source/zarr.json").get(declared("zarr.json").get("profile"), {})
    for member, keys in [("empty_dirs", empty_dirs), ("empty", [k for k, n in sizes.items() if n == 0]),
                         ("ignored", [])]:
        want = sorted(keys, key=str.encode)
        if own.get(member, []) != want:
            problems.append(f"refkv_source lists {member} {own.get(member)}, not {want}")
    return problems


def assert_covers(ir, size: int) -> None:
    """The IR is valid and its leaves cover the `size` bytes of the file it was parsed from."""
    ir.check()
    assert ir.leaves() == ([(0, size)] if size else [])


def zarrified(path, tmp_path, fmt: str, url: str | None = None, chunking: _core.Chunking | None = None):
    """(the output, the hierarchy's root group, read in memory from the output, the IR) of the
    file at `path`, which the IR reads as `fmt`, cut as `chunking` says (default: the
    convention's); the IR is valid and covers the file, and the output references it whole."""
    fmt_read, out = built_in(str(path), url, chunking=chunking)
    ir = ir_of(out)
    assert fmt_read == fmt
    data = path.read_bytes()
    assert_covers(ir, len(data))
    assert_references_the_file(out, data, tmp_path)
    return out, zarr.open_group(refkv.zarr.store(out.to_store()), mode="r", zarr_format=3), ir


def as_the_reference(path, tmp_path, fmt: str, *, same_message: bool = False, named: bool = False):
    """The IR's output of the file at `path` is the frozen reference's but `refkv_source`, its IR
    is valid and covers the file, and the output references it whole; or both reject it (with the same message, when
    `same_message`; the IR's run named as `fmt`'s when `named`, as for an HDF5 file the IMS
    reference rejects and the HDF5 profile accepts). The IR's output, or None when rejected."""
    url = f"https://data.test/{path.name}"
    try:
        _, ref = reference(str(path), url)
    except Rejected as e:
        with pytest.raises(Rejected) as got:
            built_in(str(path), url, fmt=fmt if named else None)
        if same_message:
            assert str(got.value) == str(e)  # noqa: PT017 (the reference's message, not the one raised here)
        return None
    out, _, _ = zarrified(path, tmp_path, fmt, url)
    same_hierarchy(ref, out)
    return out


# The members of a frozen root's source metadata the shipped code does not write, for the
# profiles frozen at revision 25 (tools/compare.py's UNWRITTEN).
UNWRITTEN = {"nifti": ("header_rest", "extender", "extensions", "extensions_truncated", "unparsed", "trailing")}
# The members of the root image's `ome` the IR writes and the frozen reference does not, by
# profile (tools/compare.py's ADDED): TIFF's and NDPI's `omero`, added after
# the freeze (formats/tiff/spec.md §4.4
# <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#44-arrays>, formats/ndpi/spec.md §4
# <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>).
ADDED = {"tiff": ("omero",), "ndpi": ("omero",)}
# The profiles whose edge chunks' zero padding is a range of the output's zero data source since
# the freeze, where the frozen reference pads with a literal range (tools/compare.py's
# ZERO_PADDED; formats/nifti/spec.md §7.2
# <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#72-chunks>).
ZERO_PADDED = {"nifti"}


def literal_padding(out) -> tuple[dict, list[bytes]]:
    """The references and data sources of `out` with each range of a zero data source read as
    the literal range of its bytes, and those sources left out: the padding as the frozen
    reference writes it. (A ZERO_PADDED profile has no other data source to renumber.)"""
    zeros = {i for d, i in out.data.items() if not any(d)}
    refs = {k: [bytes(p[2]) if isinstance(p, tuple) and len(p) == 3 and p[0] in zeros else p for p in v]
            for k, v in out.refs.items()}
    return refs, [d for d, i in out.data.items() if i not in zeros]


# The members of a DICOM root's source metadata that name bytes of the file (compare.py's
# FILE_RANGES).
FILE_RANGES = ("pixel_extra", "pixel_unreferenced", "pixel_fragments", "trailing")


def file_ranges_read_away(docs: dict) -> dict:
    """A DICOM output's documents with what names bytes of the file read as `true`: every
    `BulkDataURI`, and the root's FILE_RANGES members (compare.py's `without_file_ranges`)."""
    def read_away(v):
        if isinstance(v, dict):
            return {k: True if k == "BulkDataURI" else read_away(x) for k, x in v.items()}
        return [read_away(x) for x in v] if isinstance(v, list) else v

    out: dict[str, Any] = {k: read_away(v) if k.endswith(".json") else v for k, v in docs.items()}
    own = out.get("zarr.json", {}).get("attributes", {}).get("refkv_zarrified", {}).get("dicom")
    if isinstance(own, dict):
        for k in FILE_RANGES:
            if k in own:
                own[k] = True
    return out


def same_hierarchy(a, b) -> None:
    """The frozen reference's output `a` and the IR's `b` hold the same hierarchy but
    the source metadata node: documents, references and data sources. The reference
    writes the names of the revision it implements (refkv_reference.legacy), read as the
    current ones, and its root records that revision (refkv_reference.revision: 20, or 25
    for DICOM, NIfTI, IMS and NDPI), which is dropped: the shipped code records none.
    The members of `b`'s root image the reference does not write (ADDED) and its root's
    `source.size` are dropped, a DICOM output's names of bytes of the file are read as `true` on
    both sides (`file_ranges_read_away`: ranges of `refkv_source/file` in `b`, paths under the
    reference's source metadata node in `a`), and the padding of a ZERO_PADDED profile's `b` is
    read as literal ranges (`literal_padding`). An integer past 2^53 - 1 that the reference writes
    as the string of its digits (or ND2's tag) is read as the exact integer `b` writes
    (`exact_integers`)."""
    def node(o):
        # the source metadata node; under its old name only in the frozen reference's output
        return ("refkv_source", LEGACY_NODE) if o is a else ("refkv_source",)

    def docs(o):
        d = {k: json.loads(v) if k.endswith(".json") else v for k, v in o.bytes_entries.items()
             if not k.startswith(node(o))}
        if o is a:
            d = current_names(d)
        prop = d.get("zarr.json", {}).get("attributes", {}).get("refkv_zarrified", {})
        moved = UNWRITTEN.get(prop.get("profile"))
        revisions = {"dicom": DICOM_REVISION, "ims": IMS_REVISION, "ndpi": 25}
        frozen = REVISION_25 if moved else revisions.get(prop.get("profile"), FROZEN)
        if o is a and prop.get("revision") == frozen:
            del prop["revision"]
            for k in moved or ():
                prop[prop["profile"]].pop(k, None)
        if o is b:
            for k in ADDED.get(prop.get("profile"), ()):
                d["zarr.json"]["attributes"].get("ome", {}).pop(k, None)
            prop.get("source", {}).pop("size", None)
        return file_ranges_read_away(d) if prop.get("profile") == "dicom" else d

    profile = docs(b).get("zarr.json", {}).get("attributes", {}).get("refkv_zarrified", {}).get("profile")
    b_refs, b_data = literal_padding(b) if profile in ZERO_PADDED else (b.refs, list(b.data))

    def refs(o):
        return {k: v for k, v in (b_refs if o is b else o.refs).items() if not k.startswith(node(o))}

    ours = docs(b)
    assert exact_integers(docs(a), ours, safe=profile == "safe") == ours
    assert refs(a) == refs(b)
    assert list(a.data) == b_data


# The frozen twins' source metadata node, of their revision, and a key of theirs as the
# shipped code names it.
LEGACY_SOURCE = "vzip_source/"


def as_current(key: str) -> str:
    return "refkv_source/" + key[len(LEGACY_SOURCE):] if key.startswith(LEGACY_SOURCE) else key


# The codecs whose chunks the TIFF and QPTIFF profiles decode to sample their `omero` windows:
# uncompressed, Deflate and LZW tiles or strips, with or without interleaved samples.
DECODED = {"transpose", "imagecodecs_delta", "imagecodecs_floatpred", "bytes", "numcodecs.zlib", "refkv.tiff_lzw"}


def first_length(lengths) -> int:
    """The first chunk length of a `rectilinear` grid's list along an axis: `L`, or `[L, r]`."""
    head = at(lengths, 0)
    return integer(at(head, 0)) if isinstance(head, list) else integer(head)


def omero_and_expected_windows(path, profile: str) -> tuple[JSON, list[dict[str, float] | None]]:
    """The `omero` of the file at `path` zarrified, and each channel's window as the TIFF and
    QPTIFF profiles give it (formats/tiff/spec.md §4.4
    <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#44-arrays>,
    formats/qptiff/spec.md §4.3
    <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#43-arrays>), computed here
    with numpy from the coarsest level read through zarr-python: for a channel of a decoded codec
    whose samples are not RGB, the 5th and 99.9th percentiles of the middle chunk's values inside
    the array, without the fill value 0 (and values that are not finite), when they differ;
    `min`, `max` an integer type's range or the float values' extremes. Otherwise an integer
    type's range, else None."""
    g = zarr.open_group(ZarrStore(zarrify(str(path))), mode="r", zarr_format=3)
    ms = at(g.attrs, "ome", "multiscales", 0)
    a = g.get_array(string(at(ms, "datasets", -1, "path")))
    axes = [string(at(x, "name")) for x in sequence(at(ms, "axes"))]
    count = a.shape[axes.index("c")] if "c" in axes else 1
    with tifffile.TiffFile(path) as tf:
        page = tf.pages.first
        spp, pi, comp = page.samplesperpixel, page.photometric, page.compression
        bits = page.bitspersample
    rgb = spp == 3 if profile == "qptiff" else spp > 1 and (pi == 2 or (pi == 6 and comp == 7))
    codecs = sequence(a.metadata.to_dict()["codecs"])
    if at(codecs, 0, "name") == "sharding_indexed":  # the windows sample an inner chunk (`a.chunks`)
        codecs = sequence(at(codecs, 0, "configuration", "codecs"))
    decoded = {string(at(c, "name")) for c in codecs} <= DECODED
    grid = mapping(a.metadata.to_dict()["chunk_grid"])
    if grid["name"] == "rectilinear":  # the middle chunk is never the short last one: a full strip's shape
        lengths = sequence(at(grid, "configuration", "chunk_shapes"))
        chunks = [k if isinstance(k, int) else first_length(k) for k in lengths]
    else:
        chunks = a.chunks
    integer = np.issubdtype(a.dtype, np.integer)
    windows: list[dict[str, float] | None] = []
    for ch in range(count):
        window: dict[str, float] | None = None
        if decoded and not rgb:
            region = []
            for name, n, k in zip(axes, a.shape, chunks, strict=True):
                start = 0 if name == "t" else ch if name == "c" else n // 2 // k * k
                region.append(slice(start, start + (1 if name in "tc" else k)))
            v = np.sort(ndarray(a[tuple(region)]).ravel())
            v = v[v != 0] if integer else v[np.isfinite(v) & (v != 0)]
            n = len(v)
            if n and v[n * 5 // 100] < v[min(n - 1, n * 999 // 1000)]:
                lo, hi = v[n * 5 // 100].item(), v[min(n - 1, n * 999 // 1000)].item()
                extremes = [np.iinfo(a.dtype).min, np.iinfo(a.dtype).max] if integer else [v[0].item(), v[-1].item()]
                window = {"min": int(extremes[0]) if integer else extremes[0],
                          "max": int(extremes[1]) if integer else extremes[1], "start": lo, "end": hi}
        if window is None and integer:
            info = np.iinfo(a.dtype)
            # packed samples' range is their bits', not their type's
            hi = (1 << bits) - 1 if bits in (1, 12) else int(info.max)
            window = {"min": int(info.min), "max": hi, "start": int(info.min), "end": hi}
        windows.append(window)
    return mapping(at(g.attrs, "ome")).get("omero"), windows
