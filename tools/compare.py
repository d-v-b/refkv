"""Compares zarrifiers (spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>, Appendix A
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#appendix-a-conformance>;
conformance/zarrify/HARNESS.md).

Every implementation runs on every input of the corpus, which the caching
proxy (proxy.py) serves over local HTTP: the synthetic files of the
fixture directories (formats/<p>/fixtures, tools/paths.py), the synthetic stores in
the N5, Zarr and OME-Zarr ones (one directory per store,
served with the S3 listing of spec/zarrify.md §1.5
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>), the synthetic SAFE
products in formats/safe/fixtures/ (directories, and .SAFE.zip files), the
synthetic CZI files in formats/czi/fixtures/, the 205 OME-TIFFs of IDR
idr0096, and the public files and stores in formats/*/conformance/corpus.txt. For each input, all
implementations must either reject it (exit status 3) or produce equivalent
outputs; outputs are compared with the reference implementation's (the first
one).

Corpus lines are `url|name`, or `url|name|py-only` for an input larger than
the browser implementation's limit (spec/zarrify.md Appendix A
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#appendix-a-conformance>): such inputs are
skipped unless `--large` is given, and then every implementation but `web` runs on them.
Store URLs end in `/`. A line may end with the input's fingerprint, which
corpus_hash.py records and checks.

Implementations are `name=command`, where the command is run as
`command <url> <out>`. The built-in ones write vzip archives: `ref` (the
reference, the frozen Python profiles of conformance/zarrify/reference/ for
TIFF, ND2, CZI, DICOM, NIfTI, IMS, NDPI, SAFE, Zarr v2, N5 and OME-Zarr and the shipped ones
for the others; a profile added since, whose registry entry's `reference` is null, has no
reference: its inputs compare `py` with `web` alone), `py` (`python -m refkv.zarrify`) and `web` (the browser code
under Node).
Others write conformance/zarrify/HARNESS.md's JSON description; give them as `--impl name=command`.

`py` and `web` zarrify every profile through one Rust core (rust/refkv-core, natively and as
wasm32), and reference the source's bytes under `refkv_source`, as the frozen reference does not:
an implementation is compared with the reference outside `refkv_source` and without what names
the bytes there (the root's `source.size`, and DICOM's `BulkDataURI` values and pixel data
members; `without_source`, `without_file_ranges`), and `py` and `web` with each other entirely,
entry for entry (they must give the same archive contents, `refkv_source` included).
The frozen reference records the revision it implements (20 for TIFF, ND2 and CZI, 25
for DICOM, NIfTI, IMS, NDPI, SAFE, Zarr v2, N5 and OME-Zarr) in its root, where the shipped
code records the current one, and writes the names those revisions used (`vzip_source`,
`vzip_virtualized`, the convention's URLs under d-v-b/vzip), which revision 27 renamed:
compared with it, the reference's output is read with the current names, at the current
revision, and without the members of its source metadata that named its arrays under
`vzip_source` or held raw bytes (NIfTI's extensions and raw bytes; `at_revision`), and the
shipped code's without the members of its root image added since (TIFF's and NDPI's `omero`;
`without_added`) and with NIfTI's zero padding, a range of its zero data source since the
freeze, as the literal ranges the reference writes (`literal_padding`); and the reference's
integers past 2^53 − 1, which it writes as the strings of their digits (ND2's as the tag
`{"int": digits}`, and a record named `int` alone as pairs), are read as the exact integers the
shipped code writes, and in a DICOM `IS` value or an ND2 XML variant an integer the shipped code
writes as text, outside its format's range, as that text (`with_exact_integers`).

Usage: uv run python tools/compare.py <out dir>
           [--impl name=command ...] [--no-builtin web] [--quick] [--only <substring>]
           [--local]  (only the fixture files and stores, without the public corpus)
           [--fixtures <dir>]  (only the fixture files and stores under <dir>, e.g. from mutate.py)
           [--large]  (also the py-only corpus inputs, without web)
           [--shard k/n]  (only every n-th input, from the k-th: one of n parallel runs)
           [--idr-listing <file>]  (idr0096's listing, saved, instead of fetching it)

Every archive is also read by spec/bindings/vzip.md's strict reading (`strict`): an archive the
independent reader refuses, or reads differently, or that breaks a writer requirement,
counts as a crash of the implementation that wrote it.

An input whose server did not serve it (proxy.py's `Failures`) is UNAVAILABLE, not compared,
and does not fail the run (conformance/zarrify/HARNESS.md).

An output, the reference's aside, whose root declares no profile of the registry is UNDECLARED, and fails the run
even where `py` and `web` agree on it, the reference rejects or crashes on the input, or its server did not serve it.

The frozen reference is LEFT OUT of an input it cannot judge, which every other implementation reads
(`left_out`): one they read with a profile it never had, or one it rejects for a feature it is known
to lack (LACKS). `py` and `web` are still compared, and the report names each such input and why.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import shlex
import struct
import subprocess
import sys
import urllib.parse
import urllib.request
import zipfile
from collections import Counter
from collections.abc import Mapping
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

import paths

sys.path.insert(0, str(paths.REFERENCE))
sys.path.insert(0, str(paths.VZIP_CONFORMANCE))
sys.path.insert(0, str(paths.IMPLS / "python"))
sys.path.insert(0, str(paths.CONFORMANCE))
# the fixture corpus's inputs (conformance/corpus.py)
from corpus import files as corpus_files
from corpus import stores as corpus_stores
from corpus_hash import entries as corpus_entries
from exact_integers import exact_integers
from proxy import HUB, Proxy
from refkv_reference import legacy
from refkv_reference._legacy_common import same

# The fixtures (by file or store name) whose layout or verdict the profile changed after the
# freeze, which the frozen reference does not give: they and their mutants compare py with web
# alone (formats/<format>/conformance/revised.txt says which, and why).
from revised_fixtures import REVISED
from validate import validate
from vzip_impl import reader as strict_reader
from vzip_impl.errors import VzError

from refkv._narrow import mapping, sequence, string
from refkv.pb import Concat, Range, Source, decode_source_table
from refkv.profiles import (
    CONVENTION_KEY,
    REGISTRY,
    SOURCE_NODE,
)

IDR = "https://ftp.ebi.ac.uk/pub/databases/IDR/idr0096-tratwal-marrowquant/20210609-ftp-ome-tiffs/"
BUILTIN = {
    # the inputs are served from 127.0.0.1, which the reader policy refuses by default
    # (spec/refkv.md §6.7
    # <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>)
    "ref": ("vzip", ["uv", "run", "python", str(paths.REFERENCE / "cli.py"), "--allow-private-hosts"]),
    "py": ("vzip", ["uv", "run", "python", "-m", "refkv.zarrify", "--allow-private-hosts"]),
    "web": ("vzip", ["node", str(paths.JS_CONFORMANCE / "zarrify.ts"), "--allow-private-hosts"]),
}
# The profiles whose shipped implementations reference the source's bytes under refkv_source, which
# the frozen reference does not: every profile of the registry (formats/*/profile.json; a dataset
# layout is no profile).
IR_PROFILES = tuple(e["name"] for e in REGISTRY if e["kind"] != "layout")
SOURCE = SOURCE_NODE + "/"
# The names the frozen reference writes, of the revisions it implements, and their translation.
LEGACY_SOURCE = legacy.SOURCE_NODE + "/"
LEGACY_KEY = legacy.CONVENTION_KEY
current_names = legacy.current_names
# The revision each frozen profile's reference roots record (conformance/zarrify/HARNESS.md): the last before
# the profile moved to the IR (the registry's `reference`; a profile the frozen reference never
# had, such as MRC, has none).
REFERENCE_REVISIONS = {e["name"]: e["reference"] for e in REGISTRY if e["reference"] is not None}
# The members of a frozen reference root's source metadata that the shipped code does not write
# (they named arrays of the reference's vzip_source, or held raw bytes).
UNWRITTEN = {"nifti": ("header_rest", "extender", "extensions", "extensions_truncated", "unparsed", "trailing")}
# The members of the root image's `ome` the shipped code writes and the frozen reference does
# not, by profile: TIFF's and NDPI's `omero`, added after the freeze (formats/tiff/spec.md §4.4
# <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#44-arrays>, formats/ndpi/spec.md §4
# <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>).
ADDED = {"tiff": ("omero",), "ndpi": ("omero",)}
# The store profiles whose mutants all compare py with web alone: a mutated `.zarray` below the root
# leaves its array out since the freeze, where the frozen reference rejects the store
# (formats/zarr2/spec.md §3.4
# <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#34-arrays-that-are-not-presented>).
REVISED_MUTANTS = ("zarr2", "ome-zarr")
# The features the frozen reference lacks and a profile reads since the freeze, by the start of the message
# it rejects an input for one with: (the profile, the message, why). An entry needs the section of the
# profile's document that has the feature, and the change that added it.
LACKS = (
    # formats/tiff/spec.md §4.5 <https://github.com/d-v-b/refkv/blob/main/formats/tiff/spec.md#45-strips>
    ("tiff", "rejected: only tiled TIFFs are supported; the image at ",
     ("images in strips, which TIFF reads since 2026-10-27 (formats/tiff/spec.md, Strips; "
      "formats/tiff/changes/2026-10-27-images-strips-lzw-compression-5-have.md)")),
)


def unmutated(name: str) -> str:
    """A fixture's name without the `.m<k>` that mutate.py gives its mutants before the registry's
    suffix the name ends in, the longest (`a.ome.m3.tif`: `a.ome.tif`; `a.m3.nii.gz`: `a.nii.gz`),
    or at its end (the store `s.m3`: `s`); any other name as it is. (A mutant of a profile read with
    the files beside it is a directory `<name>.m<k>/` that holds its fixture under its own name.)"""
    for suffix in [*sorted((s for s in FILE_SUFFIXES if name.endswith(s)), key=len, reverse=True), ""]:
        if m := re.fullmatch(r"(.*)\.m\d+", name[: len(name) - len(suffix)]):
            return m.group(1) + suffix
    return name
# The profiles whose edge chunks' zero padding is a range of the output's zero data source since
# the freeze, where the frozen reference pads with a literal range (formats/nifti/spec.md §7.2
# <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#72-chunks>): compared with it,
# the shipped code's padding reads as literal ranges (`literal_padding`).
ZERO_PADDED = ("nifti",)


class UnreadableError(Exception):
    """An archive that spec/bindings/vzip.md's strict reading refuses, or that breaks a writer requirement."""


def _no_duplicates(pairs: list) -> dict:
    keys = [k for k, _ in pairs]
    if len(set(keys)) != len(keys):
        dups = sorted(k for k in keys if keys.count(k) > 1)[:3]
        raise UnreadableError(f"a JSON document has a duplicate member: {dups}")
    return dict(pairs)


def from_vzip(path: Path) -> dict:
    """An archive's output (§1.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>), once it
    has passed `strict`."""
    try:  # first, so that zipfile never reads what spec/bindings/vzip.md does not
        strict_reader.Archive(str(path)).close()
    except VzError as e:
        raise UnreadableError(f"strict reader: {e.cls} error: {e}") from e
    view = _zip_view(path)
    problems = strict(path, view)
    if problems:
        raise UnreadableError("; ".join(problems[:5]))
    return view


def _zip_view(path: Path) -> dict:
    """An archive's output as zipfile reads it, each entry by the name its records hold
    (`orig_filename`: `filename` is cut at a NUL and, on Windows, has `/` for `\\`, where a key is
    any UTF-8, spec/refkv.md §2.1 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#21-keys>)."""
    z = zipfile.ZipFile(path)
    sources = [_source(s) for s in decode_source_table(z.read("__vz__/sources"))]
    entries: dict[str, tuple[str, object]] = {}
    for info in z.infolist():
        name = info.orig_filename
        if name.startswith("__vz__/"):
            continue
        ex, p, ref = info.extra, 0, None
        while p < len(ex):
            hid, n = struct.unpack_from("<HH", ex, p)
            if hid == 0x7A76:
                ref = [_range(Range.decode(ex[p + 4 : p + 4 + n]))]
            elif hid == 0x7A77:
                ref = [_range(r) for r in Concat.decode(ex[p + 4 : p + 4 + n]).parts]
            p += 4 + n
        if ref is not None:
            entries[name] = ("ranges", ref)
        elif name.endswith("zarr.json"):
            entries[name] = ("json", json.loads(z.read(info), object_pairs_hook=_no_duplicates))
        else:
            entries[name] = ("bytes", hashlib.sha256(z.read(info)).hexdigest())
    return {"sources": sources, "entries": entries}


def _b64(b: bytes) -> str:
    return base64.b64encode(b).decode()


def strict(path: Path, view: dict) -> list[str]:
    """The problems spec/bindings/vzip.md finds in an archive, by code that shares nothing with the
    writers under test: the independent reader (conformance/impls/python, written from spec/bindings/vzip.md
    alone) must open it and see exactly the output `view` holds, and the archive must
    meet the writer requirements (spec/bindings/vzip.md §10
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#10-zip-container>, §11
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#11-entries>, §12
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#12-page-index-optional>, §14
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#14-writing-a-vzip-archive>) as
    conformance/vzip/validate.py,
    with its own ZIP parser, checks them: canonical payloads, reference bodies,
    duplicate names, hidden entries, CRC-32s, local headers and the page index."""
    try:
        archive = strict_reader.Archive(str(path))
    except VzError as e:
        return [f"strict reader: {e.cls} error: {e}"]
    problems: list[str] = []
    with archive:
        sources = [s.value if s.kind == "url" else {s.kind: _b64(s.value) if s.kind == "data" else s.value}
                   for s in archive.sources]
        if sources != view["sources"]:
            problems.append(f"strict reader: sources {sources[:3]} != {view['sources'][:3]}")
        keys = archive.list("")
        if set(keys) != set(view["entries"]):
            problems.append(f"strict reader: keys only it lists {sorted(set(keys) - set(view['entries']))[:5]}, "
                            f"keys only zipfile lists {sorted(set(view['entries']) - set(keys))[:5]}")
        desc_sources = [{s.kind: s.value.hex() if s.kind == "data" else s.value,
                         **{k: getattr(s, k) for k in ("size", "etag") if getattr(s, k) is not None},
                         **({"modified_not_after": s.mnf} if s.mnf is not None else {})} for s in archive.sources]
        entries, mirrored = [], set()
        for key in keys:
            try:
                e = archive._lookup(key.encode())
                assert e is not None  # a listed key
                if e.kind == "reference":
                    parts, _ = strict_reader.decode_payload(e.ref_id, e.payload, len(archive.sources))
                    ranges = [["data", _b64(p.data)] if p.data is not None else [p.source, p.offset, p.length]
                              for p in parts]
                    if view["entries"].get(key) != ("ranges", ranges):
                        problems.append(f"strict reader: {key}: ranges {ranges[:3]} differ from zipfile's")
                    mirrored.add(archive.raw(key) != b"")
                    entries.append({"key": key, "ranges": [
                        {"data": p.data.hex()} if p.data is not None else
                        {"source": p.source, "offset": p.offset, "length": p.length} for p in parts]})
                else:
                    value = archive.get(key)
                    assert value is not None  # a listed key's bytes
                    kind, seen = view["entries"].get(key, (None, None))
                    if (kind == "json" and json.loads(value) != seen) or (kind == "bytes" and (
                            hashlib.sha256(value).hexdigest() != seen)) or kind not in ("json", "bytes"):
                        problems.append(f"strict reader: {key}: bytes differ from zipfile's")
                    entries.append({"key": key, "bytes": value.hex(), "compress": e.method == 8,
                                    "pinned": archive.paged and key.encode() in archive.pinned})
            except VzError as e:
                problems.append(f"strict reader: {key}: {e.cls} error: {e}")
        if len(mirrored) > 1:
            problems.append("some reference bodies are empty and others are not")
        desc = {"sources": desc_sources, "entries": entries, "mirror": mirrored != {False},
                "page_size": 1 if archive.paged else None}
    problems += [f"writer requirement: {p}" for p in validate(path, desc)]
    return problems


def _source(s: Source) -> str | dict:
    """A source as compared: its URL, or {"data": base64} for a data source."""
    if s.url is not None:
        return s.url
    if s.data is not None:
        return {"data": base64.b64encode(s.data).decode()}
    return {"key": s.key}


def _range(r: Range) -> list:
    """A range as compared: [source, offset, length], or ["data", base64] for a literal."""
    if r.data is not None:
        return ["data", base64.b64encode(r.data).decode()]
    return [r.source, r.offset, r.length]


def from_json(path: Path) -> dict:
    """A conformance/zarrify/HARNESS.md JSON description's output."""
    d = json.loads(path.read_text())
    entries: dict[str, tuple[str, object]] = {}
    for key, v in d["entries"].items():
        if "ranges" in v:
            entries[key] = ("ranges", [["data", r["data"]] if isinstance(r, dict) else list(r) for r in v["ranges"]])
        elif "json" in v:
            entries[key] = ("json", v["json"])
        else:
            entries[key] = ("bytes", hashlib.sha256(base64.b64decode(v["base64"])).hexdigest())
    return {"sources": d["sources"], "entries": entries}


def differences(a: Mapping[str, Any], b: Mapping[str, Any]) -> list[str]:
    out = []
    if not same(a["sources"], b["sources"]):
        out.append(f"sources {a['sources']} != {b['sources']}")
    ka, kb = set(a["entries"]), set(b["entries"])
    if ka != kb:
        out.append(f"keys only in reference: {sorted(ka - kb)[:5]}, only in this one: {sorted(kb - ka)[:5]}")
    for k in sorted(ka & kb):
        # §1.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>: integers exactly
        if not same(a["entries"][k], b["entries"][k]):
            out.append(f"{k}: reference {json.dumps(a['entries'][k], default=str)[:400]} != "
                       f"{json.dumps(b['entries'][k], default=str)[:400]}")
            if len(out) > 6:
                break
    return out


def run(impl: tuple[str, list[str]], url: str, out: Path) -> tuple[str, object]:
    kind, cmd = impl
    try:
        p = subprocess.run([*cmd, url, str(out)], capture_output=True, text=True, timeout=1800,
                           check=False)
    except subprocess.TimeoutExpired:
        return "crashed", "timeout"
    try:
        if p.returncode == 3:
            return "rejected", (p.stderr.strip().splitlines() or [""])[-1][:300]
        if p.returncode or not out.exists():
            return "crashed", (p.stderr or p.stdout).strip()[-600:]
        view = from_vzip(out) if kind == "vzip" else from_json(out)
    except Exception as e:  # noqa: BLE001
        return "crashed", f"unreadable output: {type(e).__name__}: {e}"
    else:
        return "ok", view
    finally:
        out.unlink(missing_ok=True)


def check(item: tuple, impls: dict, out_dir: Path, proxy: Proxy | None = None) -> dict:
    """The verdict of each implementation on the input `item`, with its details. An output, the reference's aside,
    whose root declares no profile of the registry is UNDECLARED, whatever else the input's comparison says of it
    (`undeclared`)."""
    name, url = item[:2]
    if "py-only" in item[2:]:  # past the browser's limit: every implementation but web
        impls = {k: v for k, v in impls.items() if k != "web"}
    # a profile the frozen reference never had (its `reference` is null), or REVISED: py and web alone
    if "no-ref" in item[2:]:
        impls = {k: v for k, v in impls.items() if k != "ref"}
    results = {n: run(impl, url, out_dir / f"{name}.{n}.out") for n, impl in impls.items()}
    missing = undeclared(results)
    verdicts = compared(url, results, proxy)
    for n, why in missing.items():
        said, details = verdicts[n]
        verdicts[n] = ("UNDECLARED", [why, *([f"{said}: {d}" for d in details] if said != "equivalent" else [])])
    return {"name": name, "url": url, "verdicts": verdicts}


def undeclared(results: Mapping[str, tuple[str, object]]) -> dict[str, str]:
    """The implementations, the frozen reference aside, whose output does not declare a profile of the registry at
    its root, and what of that is missing. refkv's profiles always write one (each format's document,
    Attributes, such as formats/hdf5/spec.md §9 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#9-attributes>),
    so it is a bug of theirs, however many implementations agree on it.
    (compare.py runs no layout plugin, whose output's root is the plugin's.)"""
    out = {}
    for n, (status, value) in results.items():
        if n == "ref" or status != "ok" or profile(mapping(value), (CONVENTION_KEY,)) in IR_PROFILES:
            continue
        root: Any = mapping(mapping(value)["entries"]).get("zarr.json")
        out[n] = ("the archive has no root zarr.json, which would declare the profile" if root is None else
                  "the root zarr.json is not stored as a JSON document, which would declare the profile"
                  if root[0] != "json" else
                  f"the root's attributes have no {CONVENTION_KEY} with a profile of the registry")
    return out


def compared(url: str, results: dict[str, tuple[str, object]], proxy: Proxy | None) -> dict[str, tuple[str, list[str]]]:
    """The verdicts of comparing `results`, an input's, with each other."""
    why = proxy.unavailable(url) if proxy is not None else None
    verdicts: dict[str, tuple[str, list[str]]] = {}
    # an input the frozen reference has no verdict to give on: py and web alone
    if "ref" in results and (reason := left_out(results["ref"], [results[n] for n in results if n != "ref"],
                                                served=why is None)) is not None:
        verdicts["ref"] = ("LEFT OUT", [reason])
        results = {n: r for n, r in results.items() if n != "ref"}
    # an input whose server did not serve it (proxy.py's Failures): not compared, unless every
    # implementation read it anyway
    if why and any(status != "ok" for status, _ in results.values()):
        return {n: ("UNAVAILABLE", [why]) for n in results}
    ref_name = next(iter(results))
    ref = results[ref_name]
    shipped = ref[0] == "ok" and profile(mapping(ref[1])) in IR_PROFILES
    for n, (status, value) in results.items():
        if status == "crashed":
            verdicts[n] = ("CRASHED", [str(value)])
        elif status != ref[0]:
            why = value if status == "rejected" else ref[1] if ref[0] == "rejected" else ""
            verdicts[n] = ("DIVERGES", [f"{ref_name} {ref[0]}, this one {status}: {why}"])
        elif status == "rejected":
            verdicts[n] = ("rejects", [])
        else:
            # against the frozen reference, outside refkv_source and without what it does not write;
            # without it (no-ref), py and web entry for entry
            a, b = mapping(ref[1]), mapping(value)  # both ok: views
            if shipped and ref_name == "ref" and n != ref_name:
                ours = without_file_ranges(without_source(literal_padding(without_added(b))))
                theirs = without_file_ranges(without_source(at_revision(a)))
                diffs = differences(with_exact_integers(theirs, ours), ours)
            else:
                diffs = differences(a, b)
            verdicts[n] = ("DIVERGES", diffs) if diffs else ("equivalent", [])
    # one core, two hosts: py and web give the same archive contents, refkv_source included
    if shipped and all(results.get(n, ("",))[0] == "ok" for n in ("py", "web")) and \
            verdicts["web"][0] == "equivalent":
        diffs = differences(mapping(results["py"][1]), mapping(results["web"][1]))
        if diffs:
            verdicts["web"] = ("DIVERGES", [f"from py: {d}" for d in diffs])
    return verdicts


def left_out(ref: tuple[str, object], others: list[tuple[str, object]], *, served: bool) -> str | None:
    """Why the frozen reference's result `ref` is no verdict on an input, or None where it is one. Every
    other implementation must read the input, and the reference

    - rejects it, and they read it with a profile it never had (an HDF5 file that is not an Imaris file,
      which the HDF5 profile now takes);
    - crashes on it, of an input that was `served`, and they read it with a profile it never had; or
    - rejects it with a message that names a feature of LACKS, and they read it with its profile.

    The last two need two others, to compare with each other."""
    status, message = ref[0], (str(ref[1]).strip().splitlines() or [""])[-1]  # of a crash, its traceback's end
    if status not in ("rejected", "crashed") or not others or any(s != "ok" for s, _ in others):
        return None
    if undeclared({str(i): other for i, other in enumerate(others)}):  # no reading of the input with a profile
        return None
    profiles = {profile(mapping(value)) for _, value in others}
    unknown = not profiles & set(REFERENCE_REVISIONS)
    if unknown and (status == "rejected" or (served and len(others) > 1)):
        return f"it never had the profile {', '.join(sorted(map(str, profiles)))}; it {status}: {message}"
    if status == "rejected" and len(others) > 1:
        for name, start, reason in LACKS:
            if profiles == {name} and message.startswith(start):
                return f"it lacks {reason}; it rejected: {message}"
    return None


def profile(output: Mapping[str, Any], keys: tuple[str, ...] = (CONVENTION_KEY, LEGACY_KEY)) -> str | None:
    """The profile an output's root declares, under the first of `keys` it has."""
    root = output["entries"].get("zarr.json")
    if not root or root[0] != "json":
        return None
    attrs = root[1].get("attributes", {})
    return next((attrs[k] for k in keys if attrs.get(k)), {}).get("profile")


def at_revision(output: Mapping[str, Any]) -> Mapping[str, Any]:
    """The frozen reference's output as the shipped code names it, for comparing the
    two: when its root has the frozen reference's names (LEGACY_KEY), its source metadata
    node's keys under `refkv_source/`, and every document outside it with the current
    names (`current_names`); and when its root records the revision the reference
    implements (REFERENCE_REVISIONS), without that revision (the shipped code records none)
    and without the members of its source metadata that the shipped code does not write
    (UNWRITTEN). Any other output is unchanged."""
    root = output["entries"].get("zarr.json")
    attrs = root[1].get("attributes", {}) if root and root[0] == "json" else {}
    if LEGACY_KEY in attrs:
        output = {**output, "entries": {
            (SOURCE + k[len(LEGACY_SOURCE):] if k.startswith(LEGACY_SOURCE) else k):
                (kind, current_names(v)) if kind == "json" and not k.startswith(LEGACY_SOURCE) else (kind, v)
            for k, (kind, v) in output["entries"].items()}}
        root = output["entries"]["zarr.json"]
    prop = root[1].get("attributes", {}).get(CONVENTION_KEY) if root and root[0] == "json" else None
    p = prop.get("profile") if isinstance(prop, dict) else None
    if not isinstance(prop, dict) or p not in REFERENCE_REVISIONS or prop.get("revision") != REFERENCE_REVISIONS[p]:
        return output
    prop = {k: v for k, v in prop.items() if k != "revision"}
    if isinstance(prop.get(p), dict) and p in UNWRITTEN:
        prop[p] = {k: v for k, v in prop[p].items() if k not in UNWRITTEN[p]}
    attrs = {**root[1]["attributes"], CONVENTION_KEY: prop}
    return {**output, "entries": {**output["entries"], "zarr.json": (root[0], {**root[1], "attributes": attrs})}}


def without_added(output: Mapping[str, Any]) -> Mapping[str, Any]:
    """An output of the shipped code without the members of its root image that the frozen
    reference does not write (ADDED), for comparing the two."""
    root = output["entries"].get("zarr.json")
    drop = ADDED.get(profile(output) or "", ())
    if not drop or root is None or root[0] != "json" or not isinstance(root[1].get("attributes", {}).get("ome"), dict):
        return output
    attrs = root[1]["attributes"]
    ome = {k: v for k, v in attrs["ome"].items() if k not in drop}
    root = (root[0], {**root[1], "attributes": {**attrs, "ome": ome}})
    return {**output, "entries": {**output["entries"], "zarr.json": root}}


def literal_padding(output: Mapping[str, Any]) -> Mapping[str, Any]:
    """An output of the shipped code with each range of a data source of zero bytes read as the
    literal range of its bytes, when its profile is ZERO_PADDED, for comparing it with the frozen
    reference, which pads with literal ranges: the padding then compares by its bytes, and the
    zero data source, which no entry uses any more, drops out of `without_source`. Any other
    output is unchanged."""
    if profile(output) not in ZERO_PADDED:
        return output
    zeros = {i for i, s in enumerate(output["sources"])
             if isinstance(s, dict) and "data" in s and not any(base64.b64decode(s["data"]))}

    def literal(r: list) -> list:
        return ["data", _b64(bytes(r[2]))] if r[0] in zeros else r

    return {**output, "entries": {k: (kind, [literal(r) for r in v]) if kind == "ranges" else (kind, v)
                                  for k, (kind, v) in output["entries"].items()}}


def with_exact_integers(ref: Mapping[str, Any], ours: Mapping[str, Any]) -> dict:
    """The frozen reference's output `ref` with each JSON document's integers past 2^53 - 1 read
    as the exact integers the shipped code's `ours` writes there: its digit strings in members that
    hold numbers (a DICOM attribute of an integer VR, an IMS attribute of an integer datatype,
    NIfTI's header, NDPI's `ExposureTime`, a SAFE node's source metadata), and ND2's tag; and, in a
    DICOM `IS` value, an ND2 XML variant or a SAFE node's source metadata, an integer `ours` writes
    as its text, outside its format's range, as that text (exact_integers.py), for comparing the
    two."""
    entries = {}
    # a SAFE node's source metadata, its element values (formats/safe/spec.md §6.1
    # <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#61-values>), is numeric and ranged
    safe = profile(ours) == "safe"
    for k, (kind, v) in ref["entries"].items():
        other = ours["entries"].get(k)
        same_kind = kind == "json" and other is not None and other[0] == "json"
        entries[k] = (kind, exact_integers(v, other[1], safe=safe)) if same_kind else (kind, v)
    return {**ref, "entries": entries}


def without_source(output: Mapping[str, Any]) -> dict:
    """An output without the entries under refkv_source and without its root's `source.size`
    (the size of the file `refkv_source/file` references, which the frozen reference does not
    record), its sources those the other entries use, in order of first use (the entries in order
    of their keys' UTF-8 bytes, each one's ranges in order), renumbered: so that sources only
    refkv_source used (a store's objects no other entry references whole, the frozen reference's
    source metadata arrays) and the order a profile gives its url sources do not count, and the
    hierarchy's references still compare by source."""
    output = _without_source_size(output)
    sources = output["sources"]
    used: list = []
    index: dict[str, int] = {}
    entries = {}
    for k in sorted((k for k in output["entries"] if not k.startswith(SOURCE)), key=lambda k: k.encode()):
        kind, value = output["entries"][k]
        if kind == "ranges":
            ranges = []
            for r in value:
                if r[0] == "data":
                    ranges.append(r)
                    continue
                ident = json.dumps(sources[r[0]], sort_keys=True)
                if ident not in index:
                    index[ident] = len(used)
                    used.append(sources[r[0]])
                ranges.append([index[ident], r[1], r[2]])
            value = ranges
        entries[k] = (kind, value)
    return {"sources": used, "entries": entries}


def _without_source_size(output: Mapping[str, Any]) -> Mapping[str, Any]:
    """An output without its root's `source.size`; any other output unchanged."""
    root = output["entries"].get("zarr.json")
    prop = root[1].get("attributes", {}).get(CONVENTION_KEY) if root and root[0] == "json" else None
    source = prop.get("source") if isinstance(prop, dict) else None
    if not isinstance(prop, dict) or not isinstance(source, dict) or "size" not in source:
        return output
    prop = {**prop, "source": {k: v for k, v in source.items() if k != "size"}}
    attrs = {**root[1]["attributes"], CONVENTION_KEY: prop}
    return {**output, "entries": {**output["entries"], "zarr.json": (root[0], {**root[1], "attributes": attrs})}}


# The members of a DICOM root's source metadata that name bytes of the file (formats/dicom/spec.md
# §5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>): ranges of
# `refkv_source/file` in the shipped code, `true` for the pixel data's unreferenced bytes and
# fragments, and paths of arrays under `vzip_source` in the frozen reference.
FILE_RANGES = ("pixel_extra", "pixel_unreferenced", "pixel_fragments", "trailing")


def without_file_ranges(output: Mapping[str, Any]) -> Mapping[str, Any]:
    """A DICOM output with what names bytes of the file read as `true`, for comparing the shipped
    code's output with the frozen reference's, which names them differently: every `BulkDataURI`
    of its JSON documents, and its root's FILE_RANGES members. Whether each is there still counts.
    Any other output is unchanged."""
    if profile(output) != "dicom":
        return output

    def read_away(v: Any) -> Any:
        if isinstance(v, dict):
            return {k: True if k == "BulkDataURI" else read_away(x) for k, x in v.items()}
        if isinstance(v, list):
            return [read_away(x) for x in v]
        return v

    entries = {k: (kind, read_away(v)) if kind == "json" else (kind, v) for k, (kind, v) in output["entries"].items()}
    root = entries["zarr.json"]
    prop = root[1].get("attributes", {}).get(CONVENTION_KEY, {})
    own = prop.get("dicom")
    if isinstance(own, dict):
        own = {k: True if k in FILE_RANGES else v for k, v in own.items()}
        attrs = {**root[1]["attributes"], CONVENTION_KEY: {**prop, "dicom": own}}
        entries["zarr.json"] = (root[0], {**root[1], "attributes": attrs})
    return {**output, "entries": entries}


# The fixture files, by suffix: their profile's registry entry.
FILE_SUFFIXES = {string(s): e for e in REGISTRY for s in sequence(e["suffixes"])}


def entry_of(key: str):
    """The registry entry of the fixture file `key`: the profile of its directory, `<p>/...`, when
    that is a profile's (NIfTI and ENVI share `.hdr`, SAFE and Zarr v3 `.zip`, and ND2's expected
    arrays are `.npz`, NumPy's; mutate.py writes each mutant below its profile's directory); else,
    for a file outside them (one at the top of a `--fixtures` directory), the profile of the suffix
    its name ends in (`.nii.gz` has two)."""
    names = {string(e["name"]): e for e in REGISTRY}
    if (e := names.get(key.partition("/")[0])) is not None:
        return e
    return next(e for s, e in FILE_SUFFIXES.items() if key.rpartition("/")[2].endswith(s))


def hub_fixtures(tree: paths.FixtureTree, stores: list[str]) -> list[str]:
    """Of each store profile's synthetic stores, the one with the most files whose name does not
    say that the profile rejects it."""
    largest: dict[str, tuple[int, str, str]] = {}
    for s in stores:
        directory, _, name = s.partition("/")
        if "reject" not in name:
            n = len(tree.files(s))
            best = largest.get(directory)
            if best is None or (-n, name) < (-best[0], best[1]):
                largest[directory] = (n, name, s)
    return [largest[k][2] for k in sorted(largest)]


def corpus(proxy: Proxy, tree: paths.FixtureTree, quick: bool, local_only: bool, large: bool = False,
           idr_listing: str | None = None) -> list[tuple]:
    stores, files = corpus_stores(tree), corpus_files(tree)
    # a profile the frozen reference never had (its `reference` is null), and a fixture whose layout
    # changed after the freeze (REVISED), or a mutant of one: its files compare py with web alone
    # an input's name names its output files (check), and inputs run three at a time: a stem
    # that several files share (a generator's expected arrays, `.npy` like the NumPy profile's
    # inputs, beside its fixtures) names each by its path instead
    stems = Counter(Path(key).stem for key in files)

    def name(key: str) -> str:
        stem = Path(key).stem
        return stem if stems[stem] == 1 else key.replace("/", "__")

    items = [(f"fixture-{name(key)}", proxy.local(urllib.parse.quote(key)),
              *(["no-ref"] if entry_of(key)["reference"] is None
                or unmutated(key.rpartition("/")[2]) in REVISED else []))
             for key in files]
    registry = {string(e["name"]): e for e in REGISTRY}
    for s in stores:
        directory, _, leaf = s.partition("/")
        items.append((f"fixture-{leaf}", proxy.local_store(s),
                      *(["no-ref"] if registry[directory]["reference"] is None or unmutated(leaf) in REVISED
                        or (directory in REVISED_MUTANTS and unmutated(leaf) != leaf) else [])))
    # each store profile's largest synthetic store that it does not reject, listed the Hub's way
    # too (spec/zarrify.md §1.5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>),
    # which the frozen reference does not
    items += [(f"fixture-hub-{s.partition('/')[2]}", proxy.hub_fixture_store(s), "no-ref")
              for s in hub_fixtures(tree, stores)]
    if local_only:
        return items
    listing = (Path(idr_listing).read_text() if idr_listing else
               urllib.request.urlopen(IDR, timeout=60).read().decode())
    tiffs = sorted(set(re.findall(r'href="([^"?/][^"]*\.ome\.tiff)"', listing)))
    items += [(f"idr-{i:03d}", proxy.remote(IDR + n)) for i, n in enumerate(tiffs[:3] if quick else tiffs)]
    # each profile's public inputs, formats/<p>/conformance/corpus.txt (NDPI's are in TIFF's), named <p>-<name>
    for e in REGISTRY:
        corpus_file = paths.of(string(e["name"])).corpus
        if not corpus_file.is_file():
            continue
        prefix = f"{e['name']}-"
        # a profile the frozen reference never had: no flag of the corpus file needs to say so
        never = {"no-ref"} if e["reference"] is None else set()
        listed = [(url, name, *sorted({*flags, *never})) for url, name, flags, _ in corpus_entries(corpus_file)]
        listed = [x for x in listed if large or "py-only" not in x[2:]]
        for url, name, *flags in (listed[:3] if quick else listed):
            if url.startswith(f"{HUB}/"):  # a Hub store, served by the proxy's Hub endpoint
                target = proxy.hub(url)
            else:
                target = proxy.remote_store(url) if url.endswith("/") else proxy.remote(url)
            items.append((f"{prefix}{name}", target, *flags))
    return items


def main(argv: list[str]) -> int:
    out = Path(argv[0])
    out.mkdir(parents=True, exist_ok=True)
    opts = argv[1:]
    impls = dict(BUILTIN)
    for i, a in enumerate(opts):
        if a == "--impl":
            name, _, cmd = opts[i + 1].partition("=")
            impls[name] = ("json", shlex.split(cmd))
        if a == "--no-builtin":
            impls.pop(opts[i + 1], None)
    only = opts[opts.index("--only") + 1] if "--only" in opts else None
    tree = (paths.FixtureTree.under(Path(opts[opts.index("--fixtures") + 1])) if "--fixtures" in opts
            else paths.fixture_tree())
    proxy = Proxy(tree, Path("/tmp/vzip-proxy-cache"))  # noqa: S108 (the cache the runs share, by design)
    os.environ["HF_ENDPOINT"] = proxy.hub_endpoint  # the zarrifiers' Hub (spec/zarrify.md §1.5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>)
    listing = opts[opts.index("--idr-listing") + 1] if "--idr-listing" in opts else None
    local_only = "--local" in opts or "--fixtures" in opts
    items = corpus(proxy, tree, "--quick" in opts, local_only, "--large" in opts, listing)
    if only:
        items = [c for c in items if only in c[0]]
    if "--shard" in opts:  # k/n: every n-th input from the k-th (1-based), for parallel CI jobs
        k, n = map(int, opts[opts.index("--shard") + 1].split("/"))
        if not 1 <= k <= n:
            raise SystemExit(f"--shard {k}/{n}: k must be from 1 to n")
        items = items[k - 1 :: n]
    print(f"{len(items)} inputs, implementations: {', '.join(impls)} (reference: {next(iter(impls))})", flush=True)
    results = []
    with ThreadPoolExecutor(3) as pool:
        for r in pool.map(lambda item: check(item, impls, out, proxy), items):
            results.append(r)
            line = "  ".join(f"{n}:{v[0]}" for n, v in r["verdicts"].items())
            print(f"{r['name'][:44]:44s} {line}", flush=True)
            for n, (_verdict, details) in r["verdicts"].items():
                for d in details[:4]:
                    print(f"      {n}: {d}", flush=True)
    (out / "results.json").write_text(json.dumps(results, indent=1, default=str))
    print()
    for n in impls:
        counts: dict[str, int] = {}
        for r in results:
            if n in r["verdicts"]:  # an input this implementation did not run (py-only, no-ref)
                counts[r["verdicts"][n][0]] = counts.get(r["verdicts"][n][0], 0) + 1
        print(f"{n:10s} " + ", ".join(f"{v} {k}" for k, v in sorted(counts.items())))
    passed = ("equivalent", "rejects", "UNAVAILABLE", "LEFT OUT")
    bad = [r for r in results if any(v[0] not in passed for v in r["verdicts"].values())]
    # an UNAVAILABLE verdict's detail starts with the URL that failed (Failures.unavailable); one an input, though
    # others of its verdicts may be UNDECLARED
    unavailable = [next(v[1][0] for v in r["verdicts"].values() if v[0] == "UNAVAILABLE") for r in results
                   if any(v[0] == "UNAVAILABLE" for v in r["verdicts"].values())]
    print(f"\n{len(results)} inputs, {len(bad)} with a divergence, a crash or an output that declares no profile")
    if unavailable:
        hosts = sorted({urllib.parse.urlsplit(why).hostname or "?" for why in unavailable})
        note = f"{len(unavailable)} inputs not compared: their server did not serve them ({', '.join(hosts)})"
        print(note)
        if os.environ.get("GITHUB_ACTIONS") == "true":
            print(f"::warning title=corpus inputs unavailable::{note}")
    if without := [r["name"] for r in results if r["verdicts"].get("ref", ("",))[0] == "LEFT OUT"]:
        note = (f"{len(without)} inputs with the reference left out, the others compared with each other alone: "
                f"{', '.join(without)}")
        print(note)
        if os.environ.get("GITHUB_ACTIONS") == "true":
            print(f"::notice title=inputs the frozen reference cannot judge::{note}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
