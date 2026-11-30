"""Checks the browser Zarr v2 zarrifier's output against zarr-python's
own Zarr v2 reader.

Each store in fixtures/zarr2/ is served by the harness proxy (with
its S3 listing) and zarrified by js/conformance/zarrify.ts (the browser
code, run under Node). Every array of the archive is read through refkv.zarr
and zarr-python as Zarr v3 and must equal the same array read from the
fixture directory by zarr-python as Zarr v2 (`zarr_format=2`, which reads
`.zarray` itself and decodes chunks with numcodecs), with the same data type
and fill value. Zero-size chunk objects have no entry (spec/zarrify.md §1.4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>),
so the reference reads a copy of the store without them (zarr-python fails on
them); their keys are listed with the empty objects. Every other object must be referenced whole
(spec/zarrify.md §1.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>):
each object under `refkv_source/objects/` must read as the store's object at its unescaped key,
none may open as a Zarr node, and the keys listed as empty must be exactly
the store's empty objects, and none listed as ignored (spec/zarrify/zarr2.md §5
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#5-other-objects>).
`zarr2_reject_*` stores must be rejected.

With `--remote <store URL> <array path>`, a public store is zarrified
directly and that array is compared with zarr-python reading the Zarr v2
array over HTTP (the pixel check of conformance/zarrify/corpus_zarr2.txt).

Usage: uv run python js/test/zarr2/verify.py [<store dir> ...]
       uv run python js/test/zarr2/verify.py --remote <store URL> <array path>
"""

from __future__ import annotations

import contextlib
import json
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import numpy as np
import zarr
from zarr.storage import FsspecStore, LocalStore

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

FIXTURES = paths.FIXTURES
sys.path.insert(0, str(paths.ZARRIFY_CONFORMANCE))
from proxy import Proxy  # noqa: E402

import refkv.zarr  # noqa: E402  (a vzip archive as a zarr store; registers zlib)
from refkv._narrow import ndarray  # noqa: E402

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))  # js/test, for verify_common
from verify_common import LOOPBACK_SOURCES, OBJECTS, run, store_objects, store_source_problems  # noqa: E402

NUMCODECS = {"blosc": {"id", "cname", "clevel", "shuffle", "blocksize"}, "zlib": {"id", "level"},
             "gzip": {"id", "level"}, "zstd": {"id", "level", "checksum"}, "lz4": {"id", "acceleration"},
             "bz2": {"id", "level"}, "lzma": {"id", "format", "check", "preset", "filters"}}


def arrays_of(out: Path) -> list[str]:
    z = zipfile.ZipFile(out)
    return sorted(name[: -len("zarr.json")].rstrip("/") for name in z.namelist()
                  if name.endswith("zarr.json") and not name.startswith("refkv_source/")  # the source's bytes
                  and json.loads(z.read(name)).get("node_type") == "array")


def zarrify(url: str, out: Path) -> subprocess.CompletedProcess:
    return subprocess.run(["node", str(paths.JS_CONFORMANCE / "zarrify.ts"), "--allow-private-hosts", url,
                           str(out)], capture_output=True, text=True, check=False)


def same(got, want) -> bool:
    if want.dtype.kind in "SV" and not want.dtype.names:  # its bytes, as a last axis
        want = np.frombuffer(want.tobytes(), "u1").reshape(got.shape)
    if got.dtype.kind in "TO":  # zarr-python's own string types
        got, want = got.astype(object), want.astype(object)
    return (got.dtype == want.dtype.newbyteorder("=") and got.shape == want.shape
            and np.array_equal(got, want, equal_nan=got.dtype.kind in "fcmM"))


# A Zarr node document's name, which no key under refkv_source/objects/ ends with (spec/zarrify/zarr2.md §5
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#5-other-objects>,
# spec/zarrify/n5.md §6
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/n5.md#6-other-objects>).
NODE_NAME = re.compile(r"(?:zarr\.json|\.zarray|\.zgroup)\Z")


def objects_problems(store_dir: Path, out: Path) -> list[str]:
    """The store's objects against the archive (spec/zarrify/zarr2.md §5
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#5-other-objects>,
    spec/zarrify/n5.md §6
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/n5.md#6-other-objects>): each is
    referenced whole, an entry under refkv_source/objects/ is its object (`store_source_problems`),
    the keys listed as empty are the store's empty objects and none is listed as ignored (a
    directory has none); and no Zarr node opens under refkv_source/objects/."""
    problems = store_source_problems(out, store_objects(store_dir))
    vz = refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES)
    kept = [n for n in zipfile.ZipFile(out).namelist() if n.startswith(OBJECTS)]
    problems += [f"{n}: a node document's name, not escaped" for n in kept if NODE_NAME.match(n.rpartition("/")[2])]
    for d in sorted({"/".join(n.split("/")[:i]) for n in kept for i in range(2, n.count("/") + 1)}):
        for fmt in (None, 2, 3):
            with contextlib.suppress(Exception):  # not a node, as it should be
                zarr.open(vz, path=d, mode="r", zarr_format=fmt)
                problems.append(f"{d} opens as a Zarr node (zarr_format={fmt})")
    return problems


def check_store(store_dir: Path, out: Path, tmp: str) -> list[str]:
    copy = Path(tmp) / f"{store_dir.name}.ref"
    shutil.copytree(store_dir, copy)
    for f in copy.rglob("*"):
        if f.is_file() and f.stat().st_size == 0:
            f.unlink()
    # numcodecs takes no member it does not know; the archive keeps such members as source
    # metadata (spec/zarrify/zarr2.md §4
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/zarr2.md#4-source-metadata>), and
    # they do not change how chunks decode.
    for f in copy.rglob(".zarray"):
        try:
            z = json.loads(f.read_text())
        except json.JSONDecodeError:  # an array that is left out
            continue
        c = z.get("compressor")
        if isinstance(c, dict) and c.get("id") in NUMCODECS:
            z["compressor"] = {k: v for k, v in c.items() if k in NUMCODECS[c["id"]]}
            f.write_text(json.dumps(z))
    problems = []
    vz = refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES)
    for path in arrays_of(out):
        # zarr-python 3 refuses this fill, which zarr-python 2 reads, and its Zarr v2 reader a nested
        # structure (python/tests/ir/test_zarr2.py reads that one's bytes)
        if path in ("complex_number_fill", "struct_nested"):
            continue
        got_arr = zarr.open_array(vz, path=path, mode="r", zarr_format=3)
        want_arr = zarr.open_array(LocalStore(copy, read_only=True), path=path, mode="r", zarr_format=2)
        got, want = ndarray(got_arr[...]), ndarray(want_arr[...])
        if not same(got, want):
            problems.append(f"{path}: {got.dtype}{got.shape} differs from Zarr v2's {want.dtype}{want.shape}")
        fv, wf = got_arr.metadata.fill_value, want_arr.metadata.fill_value
        if got.dtype.kind in "fc":
            agree = wf is None or fv == wf or (np.isnan(ndarray(fv)) and np.isnan(wf))
        elif want.dtype.kind in "SVTOmM":  # a last axis's byte, or a fill that zarr-python 2 did not use
            agree = True
        else:
            agree = wf is None or fv == wf
        if not agree:
            problems.append(f"{path}: fill value {fv} != {wf}")
    return problems + objects_problems(store_dir, out)


def remote(store_url: str, path: str) -> int:
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "remote.vzip"
        p = zarrify(store_url, out)
        if p.returncode:
            print(f"FAILED: {p.stderr[-300:]}")
            return 1
        print(p.stdout.strip()[:300])
        got = ndarray(zarr.open_array(refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES), path=path, mode="r",
                                      zarr_format=3)[...])
        want = ndarray(zarr.open_array(FsspecStore.from_url(store_url, read_only=True), path=path, mode="r",
                                       zarr_format=2)[...])
        ok = same(got, want)
        print(f"{path}: {got.dtype}{got.shape}, {'equal to' if ok else 'DIFFERS from'} zarr-python's Zarr v2 "
              f"reading, {int(np.count_nonzero(want))} nonzero values")
        return 0 if ok else 1


def main(argv: list[str]) -> int:
    if argv[:1] == ["--remote"]:
        return remote(argv[1], argv[2])
    stores = [Path(a) for a in argv] or sorted(d for d in paths.of("zarr2").fixtures.iterdir() if d.is_dir())
    proxy = Proxy(FIXTURES, Path(tempfile.mkdtemp()))

    def check(store_dir: Path, out: Path, _) -> tuple[list, str]:
        return check_store(store_dir, out, str(out.parent))[:3], f"({len(arrays_of(out))} arrays)"

    return run(stores, check, url=lambda d: proxy.local_store(d.resolve().relative_to(FIXTURES.resolve()).as_posix()),
               width=40)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
