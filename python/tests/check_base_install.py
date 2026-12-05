"""Check refkv's installs without the test environment: run with the Python of an
environment where only `pip install python/` was run (CI's base-install job), or
only a wheel or the sdist was installed (the release workflow's), or, with the
argument `zarr`, only `pip install 'python/[zarr]'`.

The base install: `import refkv` imports neither xarray nor zarr, which are not
installed, nor obstore, which no install without the virtualizarr or obstore
extra has, and the operations work without them: build a ReferenceStore from a
mapping, read a bytes value and a reference, save it, reopen the archive with
refkv.open and read it again, open it over HTTP (from a server on the loopback
interface, with its source served beside it), run the conformance CLI on it, and zarrify a
NIfTI file and a TIFF, both through the Rust core (refkv._core), which the install
must have built, and a Zarr v2 store. Each optional part names the extra it needs: refkv.zarr,
and each codec's module imported directly, the `zarr` extra.

With `zarr`: zarr finds refkv's codecs and data types through refkv's `zarr.codecs` and
`zarr.data_type` entry points, before refkv.zarr is imported, refkv.zarr reads the same archive
through zarr, a FITS file's tiles and a safetensors file's bfloat16, float8 and float4 tensors
decode, and the codecs whose decoders need another extra (refkv.tiff_lzw, refkv.stream) and
the VirtualiZarr conversion name their extras.

On a free-threaded Python, the GIL is still disabled at the end: no module imported, refkv._core
among them, re-enabled it."""

import ast
import importlib
import importlib.metadata
import importlib.util
import json
import os
import sys
import sysconfig
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import override

import refkv
from refkv._narrow import at, ndarray, sequence
from refkv.errors import ArchiveError
from refkv.pb import Concat, Range, Source
from refkv.uri import file_uri

# where the repository keeps each fixture (tools/paths.py, which needs only the standard library)
sys.path.append(str(Path(__file__).resolve().parents[2] / "tools"))
from paths import fixture

mode = sys.argv[1] if len(sys.argv) > 1 else "base"
assert mode in ("base", "zarr"), f"usage: check_base_install.py [base|zarr], not {mode!r}"
absent = ["xarray", "virtualizarr", "imagecodecs", "av", "pytest", "obstore"] + (["zarr"] if mode == "base" else [])
for name in absent:
    assert importlib.util.find_spec(name) is None, f"{name} is installed: not a {mode} install"
assert "xarray" not in sys.modules, "importing refkv imported xarray"
assert "zarr" not in sys.modules, "importing refkv imported zarr"
assert not {"refkv.vzip.archive", "refkv.vzip.store"} & set(sys.modules), "importing refkv imported the ZIP code"


def registers_a_codec(path: Path) -> bool:
    """Whether the module at `path` registers a codec when it is imported: a module-level
    `register_codec("<name>", <Class>)` call, the rule by which tools/profiles.py writes a
    `zarr.codecs` entry point (this script reads only the install, so it states the rule again)."""
    return any(isinstance(node, ast.Expr) and isinstance(call := node.value, ast.Call)
               and isinstance(call.func, ast.Name) and call.func.id == "register_codec"
               and len(call.args) == 2 and not call.keywords
               and isinstance(call.args[0], ast.Constant) and isinstance(call.args[0].value, str)
               and isinstance(call.args[1], ast.Name)
               for node in ast.parse(path.read_text(encoding="utf-8")).body)


def codec_modules() -> list[str]:
    """The installed package's modules that register a codec (`registers_a_codec`), by name."""
    package = Path(refkv.__file__).parent
    return [".".join(("refkv", *p.relative_to(package).with_suffix("").parts)).removesuffix(".__init__")
            for p in sorted(package.rglob("*.py")) if registers_a_codec(p)]


def expect_import_error(extra: str, attempt) -> None:
    try:
        attempt()
    except ImportError as e:
        assert f"refkv[{extra}]" in str(e), e  # noqa: PT017 (pytest is not installed here)
        print(f"ImportError naming refkv[{extra}]: {e}")
    else:
        sys.exit(f"expected an ImportError naming refkv[{extra}]")


with tempfile.TemporaryDirectory() as d:
    os.chdir(d)
    with open("src.bin", "wb") as f:
        f.write(bytes(range(16)))
    metadata = json.dumps({"zarr_format": 3, "node_type": "array", "shape": [4], "data_type": "uint8",
                           "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [4]}},
                           "chunk_key_encoding": {"name": "default"}, "fill_value": 0,
                           "codecs": [{"name": "bytes"}]}).encode()
    mapping = {"x/zarr.json": metadata, "x/c/0": Range(source=0, offset=4, length=4),
               "y": Concat((Range(data=b"<"), Range(source=0, offset=0, length=2)))}
    local_files = refkv.Policy(schemes=frozenset({"file"}))
    store = refkv.ReferenceStore(mapping, [Source(url=file_uri("src.bin"))], policy=local_files)
    print(store.save_vzip("m.vzip"))
    reopened = refkv.open("m.vzip", policy=local_files)
    for s in (store, reopened):
        assert s.get("x/zarr.json") == metadata
        assert s.get("x/c/0") == bytes([4, 5, 6, 7])
        assert s.get("x/c/0", refkv.RangeRequest(1, 3)) == bytes([5, 6])
        assert s.get("y") == b"<\x00\x01"
        assert [s.classify(k) for k in ("x/zarr.json", "x/c/0", "nope")] == [
            "bytes", "reference", "missing"]
        assert s.list() == ["x/c/0", "x/zarr.json", "y"]
        assert s.list_dir("") == ["x", "y"]
        assert s.raw("x/c/0") == Range(source=0, offset=4, length=4).encode()
    assert reopened.max_concurrency == 8

    class Served(BaseHTTPRequestHandler):
        """The files of the directory, with range requests (`a-b` and `-n`)."""

        protocol_version = "HTTP/1.1"

        @override
        def log_message(self, format, *args):
            pass

        def do_GET(self):
            data = Path(self.path.lstrip("/")).read_bytes()
            a, b = self.headers["Range"].removeprefix("bytes=").split("-")
            a, b = (max(len(data) - int(b), 0), len(data) - 1) if a == "" else (int(a), min(int(b), len(data) - 1))
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {a}-{b}/{len(data)}")
            self.send_header("Content-Length", str(b - a + 1))
            self.end_headers()
            self.wfile.write(data[a:b + 1])

    for name in ["http_proxy", "HTTP_PROXY"]:
        os.environ.pop(name, None)
    server = ThreadingHTTPServer(("127.0.0.1", 0), Served)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_address[1]}"
    served = refkv.ReferenceStore(mapping, [Source(url=f"{base}/src.bin")])
    served.save_vzip("h.vzip", page_size=64, policy=refkv.Policy(allow_private_hosts=True))
    # an archive's own loopback address is refused by default, as its sources' are
    try:
        refkv.open(f"{base}/h.vzip").list()
    except ArchiveError as e:
        assert "loopback address" in str(e), e  # noqa: PT017 (pytest is not installed here)
    else:
        sys.exit("an archive on the loopback interface was opened without allow_private_hosts")
    over_http = refkv.open(f"{base}/h.vzip", policy=refkv.Policy(allow_private_hosts=True))
    assert over_http.list() == store.list()
    assert {k: over_http.get(k) for k in store.list()} == {k: store.get(k) for k in store.list()}
    assert over_http.stats.archive_requests >= 2
    assert over_http.stats.external_requests >= 1
    server.shutdown()
    server.server_close()
    assert "obstore" not in sys.modules, "reading over http imported obstore"

    from refkv.vzip import cli

    with open("q.json", "w") as f:
        json.dump([{"op": "get", "key": "x/c/0", "range": {"suffix": 2}},
                   {"op": "classify", "key": "y"}, {"op": "get_raw", "key": "__vz__/sources"},
                   {"op": "list", "prefix": "x/"}], f)
    out = cli.read("m.vzip", "q.json", local_files)
    assert at(out, "open", "ok"), out
    assert [at(r, "ok") for r in sequence(out["results"])] == [True] * 4, out
    assert at(out, "results", 0, "value") == "0607"
    assert at(out, "results", 1, "kind") == "reference"
    assert at(out, "results", 3, "keys") == ["x/c/0", "x/zarr.json"]

    from refkv.zarrify import zarrify, zarrify_store

    n = zarrify(str(fixture("nifti/nifti_block_x_split.nii")))
    n.save_vzip("n.vzip")
    z = zarrify_store(str(fixture("zarr2/zarr2_hierarchy")), "https://example.test/z/")
    z.save_vzip("z.vzip")
    assert (n.info["format"], z.info["format"]) == ("nifti", "zarr2")
    saved = refkv.open("n.vzip", policy=local_files)
    for key in ("zarr.json", "0/c/0/0"):  # in memory as saved
        assert n.get(key) is not None
        assert n.get(key) == saved.get(key)
    from refkv import _core  # noqa: F401  (a dependency: installing refkv built it)

    # the install holds the bindings as refkv._core (refkv/_core.abi3.so, or .pyd)
    package = Path(refkv.__file__).parent
    assert list(package.glob("_core.*")), sorted(p.name for p in package.iterdir())

    t = zarrify(str(fixture("tiff/jpeg_gray.tif")))
    t.save_vzip("t.vzip")
    assert t.info["format"] == "tiff"
    assert refkv.open("t.vzip", policy=local_files).get("zarr.json") == t.get("zarr.json")

    if mode == "zarr":
        import zarr
        import zarr.registry

        # each codec of refkv's entry points, by name, as zarr resolves it when an array names it;
        # every module of the installed package that registers a codec, wherever it is, is one entry
        # point's, so that a codec added without its entry point fails here, and no list of codecs
        # nor of their modules is kept
        assert "refkv.zarr" not in sys.modules
        points = {e.name: e for e in importlib.metadata.distribution("refkv").entry_points
                  if e.group == "zarr.codecs"}
        assert sorted(e.module for e in points.values()) == sorted(codec_modules()), points
        for name, point in points.items():
            assert zarr.registry.get_codec_class(name) is point.load(), name
        assert zarr.config.get("codecs.n5_default", None) is None  # zarr-n5's, if installed, is not overridden
        print(f"zarr resolves refkv's codecs: {', '.join(sorted(points))}")
        # each data type of refkv's entry points (ml_dtypes, which the zarr extra installs), by name
        from zarr.core.dtype import data_type_registry

        types = {e.name: e for e in importlib.metadata.distribution("refkv").entry_points
                 if e.group == "zarr.data_type"}
        data_type_registry._lazy_load()  # as zarr does when it parses a data type
        for name, point in types.items():
            assert data_type_registry.get(name) is point.load(), name
        print(f"zarr resolves refkv's data types: {', '.join(sorted(types))}")

        import refkv.zarr

        for s in (refkv.zarr.store(store), refkv.zarr.open("m.vzip", policy=local_files)):
            assert list(ndarray(zarr.open_array(s, path="x", mode="r")[:])) == [4, 5, 6, 7]
        fits = refkv.zarr.store(zarrify(str(fixture("fits/fits_comp_gzip1.fits"))))
        assert ndarray(zarr.open_array(fits, path="1", mode="r")[...]).size > 0
        lzw = refkv.zarr.store(zarrify(str(fixture("qptiff/qptiff_fl_lzw_narrow_eoi.qptiff"))))
        expect_import_error("images", lambda: zarr.open_array(lzw, path="0", mode="r")[...])
        st = refkv.zarr.store(zarrify(str(fixture("safetensors/st_dtypes.safetensors"))))
        for path in ("bf16", "f8_e4m3", "f4"):  # bfloat16, refkv.float8_e4m3fn, and float4_e2m1fn with packbits
            assert ndarray(zarr.open_array(st, path=path, mode="r")[...]).shape == (2, 4 if path == "f4" else 3)
        mp3 = refkv.zarr.store(zarrify(str(fixture("mp3/mp3_single_frame.mp3"))))
        expect_import_error("media", lambda: zarr.open_array(mp3, path="samples", mode="r")[...])
    os.chdir("/")

if mode == "base":
    assert "zarr" not in sys.modules, "the base operations imported zarr"
    expect_import_error("zarr", lambda: refkv.zarr)
    expect_import_error("zarr", lambda: importlib.import_module("refkv.zarr"))
    # and each codec's module imported directly, as zarr loads one through its entry point
    assert codec_modules(), "no module of the install registers a codec"
    for module in codec_modules():
        expect_import_error("zarr", lambda module=module: importlib.import_module(module))
expect_import_error(
    "virtualizarr", lambda: refkv.ReferenceStore.from_virtualizarr(None))  # pyrefly: ignore[bad-argument-type]
expect_import_error("virtualizarr", lambda: importlib.import_module("refkv.shards"))
expect_import_error("virtualizarr", lambda: importlib.import_module("refkv.convert"))
expect_import_error("virtualizarr", lambda: importlib.import_module("refkv.experimental_virtualizarr"))
assert "xarray" not in sys.modules, "refkv imported xarray"
if sys.version_info >= (3, 13) and sysconfig.get_config_var("Py_GIL_DISABLED"):
    assert not sys._is_gil_enabled(), "an import re-enabled the GIL"
    print("free-threaded: the GIL is still disabled")
print(f"{mode} install: ok, without xarray" + (" or zarr" if mode == "base" else ""))
