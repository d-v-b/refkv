"""refkv.build, the tools to build an output from the IR (the design of d-v-b/refkv#278): `read`
and `Parsed`, values, `Array` and `Written`, `seal` and `project`."""

import asyncio
import dataclasses
import functools
import gc
import importlib
import io
import json
import struct
import threading
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, BinaryIO, cast

import h5py
import numpy as np
import paths
import pytest
import tifffile
from helpers import accepted_fixtures, fixture_url, zarrified_fixture
from outputs import zarrified

import refkv
from refkv import ReferenceStore, _sync
from refkv.build import (
    MAX_PAYLOAD,
    Array,
    Copy,
    Data,
    Literal,
    Ref,
    SealError,
    Shared,
    Value,
    Written,
    Zeros,
    concat,
    cut,
    fits,
    payload_size,
    project,
    project_async,
    read,
    read_async,
    seal,
    value,
)
from refkv.entries import _Counting
from refkv.errors import Rejected, RequestError, ResolutionError
from refkv.ir.output import PAGE_SIZE
from refkv.pb import Range
from refkv.pb import parts as reference_parts
from refkv.policy import Policy, crc32c, range_crc32c
from refkv.zarrify import zarrify

# the module of the function `refkv.build.seal`
seal_module = importlib.import_module("refkv.pipeline.seal")

# a fixture or two of each file profile (and files read as stores), and whether the call asks for checksums
CASES = [
    ("czi/czi_gray16_tczyx.czi", False),
    ("mp3/mp3_abr_xing.mp3", False),
    ("nifti/nifti_block_rows_edge_rgba.nii", False),
    ("zarr2/zarr2_codecs/", False),  # a store, named under a URL it is served from
    ("n5/n5_compressions/", False),
    ("zarr2/zarr2_root_array_objects/", False),  # a root array, refkv_source's objects below it
    ("dicom/dicom_bigendian_mono16.dcm", False),
    ("fits/fits_gzip_image.fits.gz", False),
    ("flac/flac_mono_16.flac", False),
    ("grib/grib_complex.grib2", False),
    ("hdf5/hdf5_compounds.h5", False),
    ("ims/ims_2d_no_metadata.ims", False),
    ("lif/lif_xlef_tree.xlef", False),
    ("mp4/mov_h264_aac.mov", False),
    ("mrc/mrc_chunk_rows.mrc", True),
    ("nd2/nd2_padded_rgb.nd2", False),
    ("ndpi/ndpi_levels.ndpi", False),
    ("npy/npy_c_float64.npy", False),
    ("nrrd/nrrd_detached_raw.nhdr", False),
    ("qptiff/qptiff_fl_uint8_lzw.qptiff", False),
    ("safe/safe_l1c.SAFE.zip", False),
    ("safetensors/st_dtypes.safetensors", False),
    ("tiff/bilevel_tiled.tif", False),
    ("tiff/strips_uint8.tif", True),
    ("vsi/vsi_png.vsi", False),
    ("zarr3/zarr3_hierarchy.zip", False),
]


def _resealed_differs(path: str, url: str | None, checksums: bool,
                      built: ReferenceStore | str | None = None) -> list[str]:
    """What differs between `seal` of `project`'s output of the input at `path` and the store
    `zarrify` writes of it (none: the same), or the two outcomes, when either refuses it; `built`
    the store, or `Rejected: <message>`, `zarrify` gave already, if it has
    (helpers.zarrified_fixture)."""
    try:
        with read(path, url, checksums=checksums) as p:
            pr = project(p)
            store = seal(pr.written, [p])
            assert pr.checksums is checksums
    except Rejected as e:
        resealed: ReferenceStore | str = f"Rejected: {e}"
    else:
        resealed = store
    if built is None:
        try:
            built = zarrify(path, url, checksums=checksums)
        except Rejected as e:
            built = f"Rejected: {e}"
    if isinstance(resealed, str) or isinstance(built, str):
        return [] if resealed == built else [str(resealed), str(built)]
    return [what for what, a, b in [
        ("sources", resealed.sources, built.sources),
        ("mapping", resealed.mapping, built.mapping),
        ("read_at_open", sorted(resealed.read_at_open), sorted(built.read_at_open)),
        ("compressed", sorted(resealed.compressed), sorted(built.compressed)),
    ] if a != b]


@pytest.mark.parametrize(("name", "checksums"), CASES, ids=[n for n, _ in CASES])
def test_seal_of_the_built_in_output_reads_what_zarrify_writes(name, checksums):
    """`seal` of `project`'s output is the store `zarrify` writes: the same source table, numbered
    by the core's one rule for both, and the same entries, the values the built-in projection made
    as values of the input's sources, read at open and compressed alike."""
    path = str(paths.fixture(name)) + ("/" if name.endswith("/") else "")
    url = f"https://example.invalid/{name}" if name.endswith("/") else None  # a local store needs one
    assert _resealed_differs(path, url, checksums) == []


def test_seal_of_the_built_in_output_reads_what_zarrify_writes_for_every_fixture():
    """As above, for every fixture its profile accepts (`helpers.accepted_fixtures`, each named by
    `helpers.fixture_url`, whose store `zarrify` writes the session shares: `zarrified_fixture`),
    without checksums: the whole corpus, so that the built-in output and the re-sealed one cannot
    drift apart for an input no case above names. A fixture whose projection refuses it (a TIFF
    predictor the convention does not read) is refused alike by both."""
    keys = [paths.fixture_key(path) + ("/" if path.is_dir() else "") for path, _ in accepted_fixtures()]
    differ = {key: d for key in keys
              if (d := _resealed_differs(str(paths.fixture(key.removesuffix("/"))), fixture_url(key), False,
                                         zarrified_fixture(key)))}
    assert len(accepted_fixtures()) > 1000
    assert differ == {}


@pytest.mark.parametrize(("name", "url"), [
    ("tiff/strips_uint8.tif", None),
    ("nrrd/nrrd_detached_raw.nhdr", None),  # a file read with the one beside it: a store run's output
    ("zarr2/zarr2_codecs/", "https://example.invalid/zarr2_codecs/"),  # a store
])
def test_seal_makes_an_output_the_core_sealed_the_store_as_it_is(name, url):
    """An output of the core's projection (the built-in layout's) is sealed as it is, with no
    inputs and the `info` given, its url sources checked only when asked, and it reads under the
    policy that reads the input's own files: each entry under `refkv_source/` is its file's bytes.
    (`zarrify` returns this `seal` of the output, so it is no check of it; that the store is the
    one `seal` makes of `project`'s values is
    `test_seal_of_the_built_in_output_reads_what_zarrify_writes_for_every_fixture`'s.)"""
    path = str(paths.fixture(name)) + ("/" if name.endswith("/") else "")
    fmt, out = zarrified(path, url)
    assert seal_module.core_sealed(out)
    info = {"format": fmt, **out.summary}
    store = seal(out, [], info=info, check_sources=url is not None)
    assert store.info == info
    if url is None:  # a store's url names objects no server serves
        source = [k for k in store.list() if k.startswith("refkv_source/")]
        assert source
        for k in source:
            file = Path(path) if k == "refkv_source/file" else Path(path).with_name(k.rpartition("/")[2])
            assert store.get(k) == file.read_bytes(), k


def test_seal_refuses_inputs_beside_an_output_the_core_sealed():
    path = str(paths.of("tiff").fixtures / "strips_uint8.tif")
    _, out = zarrified(path)
    with read(path) as p, pytest.raises(SealError) as e:
        seal(out, [p])
    assert e.value.code == "inputs"


def test_seal_refuses_a_policy_that_is_not_a_policy_beside_an_output_the_core_sealed():
    _, out = zarrified(str(paths.of("tiff").fixtures / "strips_uint8.tif"))
    with pytest.raises(SealError, match=r"a policy is a refkv\.Policy, not str") as e:
        seal(out, [], policy="x")  # type: ignore[arg-type]
    assert e.value.code == "inputs"


def test_seal_refuses_info_that_is_not_a_mapping_beside_an_output_the_core_sealed():
    _, out = zarrified(str(paths.of("tiff").fixtures / "strips_uint8.tif"))
    with pytest.raises(SealError, match="info is a mapping, not list") as e:
        seal(out, [], info=[1])  # type: ignore[arg-type]
    assert e.value.code == "inputs"


def test_seal_checks_the_sources_of_an_output_the_core_sealed_when_asked():
    _, out = zarrified(str(paths.of("tiff").fixtures / "strips_uint8.tif"), "http://127.0.0.1/a.tif")
    assert seal(out, [], check_sources=False).sources[0].url == "http://127.0.0.1/a.tif"
    with pytest.raises(SealError, match="the store's reader policy refuses a source") as e:
        seal(out, [])
    assert e.value.code == "inputs"


def test_seal_checksums_a_whole_file_in_pieces(monkeypatch):
    """The reference to a whole file (`refkv_source/file`) is read in pieces to checksum it, never
    in one read, and its checksum is the file's CRC-32C."""
    path = paths.of("tiff").fixtures / "strips_uint8.tif"
    sealing = importlib.import_module("refkv.pipeline.seal")  # the module of the function `refkv.build.seal`
    monkeypatch.setattr(sealing, "range_crc32c", functools.partial(range_crc32c, block=1000))
    with read(str(path), checksums=True) as p:
        asked: list[int] = []
        reads = p._read_ranges
        monkeypatch.setattr(p, "_read_ranges", lambda ranges: asked.extend(n for *_, n in ranges) or reads(ranges))
        store = seal(project(p).written, [p])
    whole = store.mapping["refkv_source/file"]
    assert isinstance(whole, Range)
    [r] = reference_parts(whole)
    assert r.crc32c == crc32c(path.read_bytes())
    assert asked
    assert max(asked) <= 1000


@pytest.mark.parametrize("name", [
    "npy/npy_c_float64.npy",
    "tiff/edge_aperio_position.tif",  # its built-in output reads a chunk, for its omero windows
    "nrrd/nrrd_detached_raw.nhdr",  # a file read with the one beside it
    "zarr2/zarr2_codecs/",  # a store, whose run decides its profile
])
def test_read_makes_no_output_and_project_makes_it_when_asked(name):
    """`read` parses and stops: the input's profile and its convention's version are the run's,
    not read from an output; `project` makes the built-in output when asked, once, and gives it
    again after the input is closed."""
    path = str(paths.fixture(name)) + ("/" if name.endswith("/") else "")
    url = f"https://example.invalid/{name}" if name.endswith("/") else None
    with read(path, url) as p:
        first = project(p)
        declared = json.loads(cast("bytes", first.written["zarr.json"]))["attributes"]["refkv_zarrified"]
        assert (p.profile, p.version) == (declared["profile"], declared["version"])
        assert dict(project(p).written) == dict(first.written)
    assert dict(project(p).written) == dict(first.written)
    assert seal(first.written, [p]).mapping == zarrify(path, url).mapping


def test_project_asked_for_together_makes_one_output():
    """Callers that ask for an input's built-in output at once, from threads or from one loop, get
    the one output: the first makes it, with its reads, and the others wait for it."""
    path = paths.of("tiff").fixtures / "edge_aperio_position.tif"  # its built-in output reads a chunk
    with read(path) as p, ThreadPoolExecutor(4) as pool:
        from_threads = list(pool.map(project, [p] * 4))
        assert all(dict(x.written) == dict(from_threads[0].written) for x in from_threads)

    async def together(q):
        return await asyncio.gather(project_async(q), project_async(q), project_async(q))

    with read(path) as q:
        from_a_loop = asyncio.run(together(q))
        assert all(x.keys() == from_threads[0].keys() for x in from_a_loop)
        assert seal(from_a_loop[0].written, [q]).mapping == zarrify(str(path)).mapping


def test_a_cancelled_caller_of_project_leaves_the_others_their_output():
    """The built-in output is made by a task of its own, not by the caller that asked first: of
    two callers that ask together, whichever is cancelled, while a thread of the work is inside
    the run, stops waiting; the work goes on, once, the other gets the output, and it is there
    for a later call."""
    path = paths.of("tiff").fixtures / "edge_aperio_position.tif"

    async def two_callers(cancel: str) -> tuple[int, list[str]]:
        with read(path) as p:
            real, gate, calls = cast("Any", p._parse), threading.Event(), 0

            class Held:
                """The parse, its output held back on a thread until `gate` opens."""

                async def output_async(self, written: bool = True):
                    nonlocal calls
                    calls += 1
                    await asyncio.to_thread(gate.wait)
                    return await real.output_async(written)

                def close(self) -> None:
                    real.close()

            cast("Any", p)._parse = Held()
            tasks = {"first": asyncio.create_task(project_async(p))}
            await asyncio.sleep(0)  # the first has asked, and the work has begun
            tasks["second"] = asyncio.create_task(project_async(p))
            await asyncio.sleep(0)
            tasks[cancel].cancel()
            with pytest.raises(asyncio.CancelledError):
                await tasks[cancel]
            gate.set()
            other = await tasks["second" if cancel == "first" else "first"]
            again = await project_async(p)
            assert dict(again.written) == dict(other.written)
            return calls, sorted(other.written)

    once, keys = asyncio.run(two_callers("second"))
    once_too, same_keys = asyncio.run(two_callers("first"))
    assert (once, once_too) == (1, 1)
    assert keys == same_keys == sorted(project(read_closing(path)).written)


def test_a_failed_built_in_output_is_made_again_when_next_asked_for():
    with read(paths.of("npy").fixtures / "npy_c_float64.npy") as p:
        real, failures = cast("Any", p._parse), [OSError("the read failed")]

        class Failing:
            """The parse, whose output fails the first time."""

            async def output_async(self, written: bool = True):
                if failures:
                    raise failures.pop()
                return await real.output_async(written)

            def close(self) -> None:
                real.close()

        cast("Any", p)._parse = Failing()
        with pytest.raises(OSError, match="the read failed"):
            project(p)
        assert "zarr.json" in project(p).written


def read_closing(path):
    """A `Parsed` of `path` that a test projects once and leaves closed."""
    with read(path) as p:
        project(p)
    return p


def test_project_refuses_an_input_closed_before_its_output_was_asked_for():
    p = read(paths.of("npy").fixtures / "npy_c_float64.npy")
    p.close()
    with pytest.raises(ValueError, match="closed before its built-in output was asked for"):
        project(p)


def test_a_parsed_input_holds_its_file_until_it_is_closed(tmp_path):
    """`read` keeps the input open, for `project`: a local file is mapped until the `Parsed` is
    closed, by `with`, by `async with` or by `close()` (twice is once), and one collected
    unclosed warns and releases it."""
    path = tmp_path / "x.npy"
    np.save(path, np.arange(64, dtype=np.uint8))

    def mapping(parsed):
        return cast("Any", parsed._parse).parse._transport.data  # the file's mapping, which the run read through

    with read(path) as p:
        held = mapping(p)
        assert not held.closed
        assert p.bytes((0, 128, 2)) == b"\x00\x01"
    assert (p.closed, held.closed) == (True, True)
    p.close()

    async def with_async():
        async with await read_async(path) as q:
            inside = mapping(q)
            assert not inside.closed
        return q, inside

    q, held = _sync.run(with_async())
    assert (q.closed, held.closed) == (True, True)

    left = [read(path)]
    held = mapping(left[0])

    def forget():
        left.clear()
        gc.collect()

    with pytest.warns(ResourceWarning, match="unclosed refkv.build.Parsed"):
        forget()
    assert held.closed

    # a file read with the one beside it: both are released
    with read(paths.of("nrrd").fixtures / "nrrd_detached_raw.nhdr") as beside:
        files = cast("Any", beside._parse)._close.__self__.transports  # the files the run opened, by key
        assert len(files) == 2
        assert not any(t.data.closed for t in files.values())
    assert all(t.data.closed for t in files.values())


# ---- the TIFF stack, built from the IR: one TIFF file of every page of several (test case 2)

OFFSETS = {273: 279, 324: 325}  # StripOffsets, TileOffsets, by their byte counts
LEFT_OUT = {330, 34665, 34853, 40965, 288, 289, 400}  # tags that point elsewhere in the old file
SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8}


def _pages(p):
    """Each page of `p`'s main IFD chain: its entries (tag, type, count, value bytes), and its strips
    or tiles as (offset, length), from the IR: tags by `ir.value`, their values by `bytes`."""
    ir, out, n = p.ir, [], 0
    while ir.at(f"ifds/{n}") is not None:
        entries, parts = [], None
        tags = sorted({int(path.split("/")[3]) for i in range(len(ir))
                       if (path := ir.path(i)).startswith(f"ifds/{n}/tags/") and "~" not in path.split("/")[3]})
        for tag in tags:
            entry = ir.value(ir.index(f"ifds/{n}/tags/{tag}/entry"))
            held = ir.at(f"ifds/{n}/tags/{tag}/value")
            if tag in LEFT_OUT or tag in OFFSETS.values() or held is None or entry["type"] not in SIZES:
                continue
            if tag in OFFSETS:
                counts = ir.value(ir.index(f"ifds/{n}/tags/{OFFSETS[tag]}/value"))
                parts = (tag, list(zip(ir.value(held), counts, strict=True)))
                continue
            entries.append((tag, entry["type"], entry["count"], p.bytes(held)))
        assert parts is not None
        out.append((entries, *parts))
        n += 1
    return out


def stack(inputs):
    """`stack.tif`: the pages of `inputs`, in order, as one classic TIFF, a header and new IFDs as a
    `Data` part, then every strip or tile as a range of its file."""
    order = {p.ir.value(p.ir.index("header/byte_order")) for p in inputs}
    assert len(order) == 1
    bo = "<" if order.pop() == "II" else ">"
    pages = [(p, *page) for p in inputs for page in _pages(p)]

    def entries(tags, code, parts, offsets):
        n = len(parts)
        return sorted([*tags, (code, 4, n, struct.pack(f"{bo}{n}I", *offsets)),
                       (OFFSETS[code], 4, n, struct.pack(f"{bo}{n}I", *(m for _, m in parts)))])

    ifd_at, at = [], 8
    for _, tags, code, parts in pages:
        ifd_at.append(at)
        es = entries(tags, code, parts, [0] * len(parts))
        at += 2 + 12 * len(es) + 4 + sum(len(v) + len(v) % 2 for *_, v in es if len(v) > 4)
    head = bytearray((b"II*\0" if bo == "<" else b"MM\0*") + struct.pack(bo + "I", ifd_at[0]))
    strips, cursor = [], at
    for k, (p, tags, code, parts) in enumerate(pages):
        offsets = []
        for offset, length in parts:
            offsets.append(cursor)
            cursor += length
            strips.append(Ref(p, 0, offset, length))
        es = entries(tags, code, parts, offsets)
        values_at = ifd_at[k] + 2 + 12 * len(es) + 4
        ifd, values = bytearray(struct.pack(bo + "H", len(es))), bytearray()
        for c, t, n, v in es:
            if len(v) <= 4:
                field = v.ljust(4, b"\0")
            else:
                field = struct.pack(bo + "I", values_at + len(values))
                values += v + b"\0" * (len(v) % 2)
            ifd += struct.pack(bo + "HHI", c, t, n) + field
        ifd += struct.pack(bo + "I", ifd_at[k + 1] if k + 1 < len(pages) else 0)
        head += ifd + values
    return concat(Data(bytes(head)), *strips, merge=True)


@pytest.mark.parametrize("byteorder", ["<", ">"])
def test_a_stack_of_tiffs_built_from_the_ir(tmp_path, byteorder):
    """One TIFF of the pages of several, every tag but the pointers copied from the IR's bytes:
    its pages read back equal to the files', in both byte orders, across strips, tiles, zlib with
    a predictor, RGB, floats, an OME-TIFF of several pages, and a file of pages with neither OME-XML nor an
    ImageJ description, which refkv's own image rejects and `read` reads (the design of d-v-b/refkv#278, "What a
    caller writes")."""
    rng = np.random.default_rng(0)
    plane = rng.integers(0, 4000, (64, 96), dtype=np.uint16)
    inputs: dict[str, tuple[np.ndarray, dict[str, Any]]] = {
        "a": (plane, {}),
        "b": (plane, {"rowsperstrip": 7, "compression": "zlib", "predictor": True}),
        "c": (plane, {"tile": (32, 32)}),
        "d": (rng.integers(0, 255, (64, 96, 3), dtype=np.uint8), {"photometric": "rgb", "compression": "zlib"}),
        "e": (rng.random((3, 64, 96), dtype=np.float32), {"ome": True}),  # three planes, as OME-XML maps them
        "f": (rng.integers(0, 4000, (2, 64, 96), dtype=np.uint16), {"metadata": None}),  # two pages, nothing more
    }
    paths = []
    for name, (array, options) in inputs.items():
        paths.append(tmp_path / f"{name}.tif")
        kwargs: dict[str, Any] = {"photometric": "minisblack", **options}
        tifffile.imwrite(paths[-1], array, byteorder=byteorder, **kwargs)

    parsed = [read(p) for p in paths]
    store = seal(Written({"stack.tif": stack(parsed)}), parsed)
    for p in parsed:
        p.close()  # without checksums, sealing and saving read nothing more of an input
    store.save_vzip(tmp_path / "stack.vzip")
    data = refkv.open(str(tmp_path / "stack.vzip"), policy=store.policy).get("stack.tif")
    expected = []
    for path in paths:
        with tifffile.TiffFile(path) as tf:
            expected += [page.asarray() for page in tf.pages]
    assert data is not None
    with tifffile.TiffFile(io.BytesIO(data)) as tf:
        assert tf.byteorder == byteorder
        got = [page.asarray() for page in tf.pages]
    assert len(got) == len(expected) == 9
    for g, e in zip(got, expected, strict=True):
        np.testing.assert_array_equal(g, e)
    assert len(store.sources) == len(paths) + 1  # each file, then the header's data source


# ---- values

def test_values(tmp_path):
    """`cut`, `concat` and `payload_size` over every kind of part: what they read, and a payload
    measured with every source index at its largest, so that `fits` never passes a value `seal`
    refuses."""
    np.save(tmp_path / "x.npy", np.zeros(512))
    with read(tmp_path / "x.npy") as p:
        blob = b"header!!"
        v = concat(Literal(b"ab"), Ref(p, 0, 10, 20), Data(blob), Zeros(5), Shared(b"tables"))
        assert v.size == 2 + 20 + 8 + 5 + 6
        assert cut(v, 0, 2).parts == (Literal(b"ab"),)
        assert cut(v, 5, 12).parts == (Ref(p, 0, 13, 7),)
        assert cut(v, 25, 30).parts == (Data(blob, 3, 5),)
        assert cut(v, 30, 33).parts == (Zeros(3),)
        assert cut(v, 36, 38).parts == (Data(b"tables", 1, 2),)
        assert concat(Ref(p, 0, 0, 4), Ref(p, 0, 4, 4), merge=True).parts == (Ref(p, 0, 0, 8),)
        assert concat(Data(blob, 0, 3), Data(blob, 3, 5), merge=True).parts == (Data(blob, 0, 8),)
        assert concat(Ref(p, 0, 0, 4), Ref(p, 0, 4, 4)).parts == (Ref(p, 0, 0, 4), Ref(p, 0, 4, 4))
        assert payload_size(Ref(p, 0, 1, 1)) == 1 + 4 + 1 + 1 + 1 + 1  # source at its largest: 5 bytes
        assert payload_size(Ref(p, 0, 1, 1), checksums=True) == payload_size(Ref(p, 0, 1, 1)) + 6
        many = concat(*(Ref(p, 0, 2 * k, 1) for k in range(7000)))
        assert fits(many) is not None
        assert fits(Ref(p, 0, 0, 1)) is None
        sealed = seal(Written({"small": concat(*(Ref(p, 0, 2 * k, 1) for k in range(100)))}), [p])
        with read(tmp_path / "x.npy", checksums=True) as q:  # fits counts the checksums its input takes
            crcs = concat(*(Ref(q, 0, k, 1) for k in range(4096)))
            assert fits(crcs) is not None
            assert fits(crcs, checksums=False) is None
        small = sealed.mapping["small"]
        assert not isinstance(small, bytes)
        assert len(small.encode()) <= payload_size(
            concat(*(Ref(p, 0, 2 * k, 1) for k in range(100))))


def test_written_keeps_its_placements():
    """`Written` merges entries and placements with `|` and `|=`; a plain dict update keeps the
    entries alone."""
    a = Written({"x/zarr.json": b"{}"}, at_open={"x/zarr.json": False}, stored={"x/zarr.json"})
    b = Written({"y": b"y"}, at_open={"y": True})
    both = a | b
    assert set(both) == {"x/zarr.json", "y"}
    assert both.at_open == {"x/zarr.json": False, "y": True}
    assert both.stored == {"x/zarr.json"}
    a |= {"z": Literal(b"z")}
    assert a["z"] == Value((Literal(b"z"),))
    both["y"] = Literal(b"now a value")
    assert "y" not in both.at_open
    plain = dict(both)
    assert set(plain) == {"x/zarr.json", "y"}


def test_parsed(tmp_path):
    """The accessors `read` gives over a TIFF's IR: a strip's reference and span, a tag's bytes
    from the IR and a range's from the file, the element at a byte, and the gaps."""
    path = tmp_path / "a.tif"
    tifffile.imwrite(path, np.arange(64 * 96, dtype=np.uint16).reshape(64, 96), photometric="minisblack",
                     rowsperstrip=16, compression="zlib")
    with read(path) as p, tifffile.TiffFile(path) as tf:
        page = tf.pages[0]
        assert p.profile == "tiff"
        assert p.version == 0
        assert p.plain_file
        d = p.description
        assert d is not None
        assert (d["chain"], d["ifds"][0]["offset"], d["ifds"][0]["tags"]["278"]["value"]) == ([0], page.offset, [16])
        assert p.sources[0].size == path.stat().st_size
        strip = p.ir.index("ifds/0/strips/1")
        assert p.reference(strip) == Value((Ref(p, 0, page.dataoffsets[1], page.databytecounts[1]),))
        assert p.span(strip) == Ref(p, 0, page.dataoffsets[1], page.databytecounts[1])
        assert p.element_at(0, page.dataoffsets[1] + 3) == (strip, None)
        assert p.bytes(p.ir.index("ifds/0/tags/305/value")).startswith(b"tifffile")
        whole = path.read_bytes()
        assert p.bytes((0, 0, 8), (0, 4, 8), (0, 0, 8)) == [whole[0:8], whole[4:12], whole[0:8]]  # read once
        head, raw = p.bytes((0, 0, 4), strip)
        assert head == b"II*\0"
        assert len(raw) == page.databytecounts[1]
        size = p.sources[0].size
        assert size is not None
        for gap in p.gaps():
            assert 0 <= gap.offset < size


def test_a_value_of_many_reads_is_its_readers_to_read(tmp_path):
    """`seal` writes a value whatever reads it takes: the reader's policy decides whether it reads
    it (spec/refkv.md §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>
    rule 5)."""
    path = _npy(tmp_path, n=1100 * (1 << 17))
    with read(path) as p:
        far = concat(*(Ref(p, 0, k << 17, 1) for k in range(1025)))
        default = seal(Written({"v": far}), [p])
        allowing = seal(Written({"v": far}), [p], policy=Policy(max_reads=2048))
        with pytest.raises(RequestError, match="1025 reads"):
            default.get("v")
        data = path.read_bytes()
        assert allowing.get("v") == bytes(data[k << 17] for k in range(1025))


def test_a_built_in_chunk_past_a_readers_reads_is_sealed_as_zarrify_writes_it(tmp_path):
    """An HDF5 string array whose strings lie far apart gives a chunk of more than 1024 reads:
    `seal(project(p).written, [p])` is `zarrify`'s store, and the default reader refuses that `get`."""
    path = tmp_path / "far.h5"
    with h5py.File(path, "w", libver="earliest") as f:
        strings = f.create_dataset("s", (1100,), dtype=h5py.string_dtype())
        for i in range(1100):
            strings[i] = f"v{i}" * 3000  # each its own heap collection
            f.create_dataset(f"pad{i}", (70000,), "u1", fillvalue=0, track_times=False)[0] = 1
    built = zarrify(str(path))
    with read(path) as p:
        store = seal(project(p).written, [p])
    assert store.sources == built.sources
    assert store.mapping == built.mapping
    with pytest.raises(RequestError, match="1100 reads"):
        store.get("s/c/0")


# ---- what seal refuses: one test each

def _npy(tmp_path, name="x.npy", n=4096):
    """A NumPy file of `n` zero bytes, written sparse."""
    path = tmp_path / name
    with path.open("wb") as f:
        np.lib.format.write_array_header_1_0(f, {"descr": "|u1", "fortran_order": False, "shape": (n,)})
        f.truncate(f.tell() + n)
    return path


def test_seal_refuses_a_key_the_archive_cannot_hold(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"__vz__/x": b"x"}), [p])
    assert e.value.code == "key"


def test_seal_refuses_a_range_past_its_source(tmp_path):
    with read(_npy(tmp_path)) as p:
        size = p.sources[0].size
        assert size is not None
        with pytest.raises(SealError) as e:
            seal(Written({"v": Ref(p, 0, size - 1, 2)}), [p])
    assert e.value.code == "range"


def test_seal_refuses_a_payload_past_the_limit(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Literal(bytes(MAX_PAYLOAD))}), [p])
    assert e.value.code == "payload"


def test_seal_refuses_a_copy_left_unfilled(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Copy(Ref(p, 0, 0, 4))}), [p])
    assert e.value.code == "copy"


def test_seal_refuses_a_ref_to_an_input_it_was_not_given(tmp_path):
    with read(_npy(tmp_path)) as p, read(_npy(tmp_path, "y.npy")) as q, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(q, 0, 0, 4)}), [p])
    assert e.value.code == "inputs"


def test_seal_refuses_inputs_read_with_and_without_checksums(tmp_path):
    with read(_npy(tmp_path)) as p, read(_npy(tmp_path, "y.npy"), checksums=True) as q, \
            pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4)}), [p, q])
    assert e.value.code == "inputs"


def test_seal_refuses_one_file_read_with_two_sizes(tmp_path):
    path = _npy(tmp_path)
    with read(path) as p:  # closed, it still knows the size it read
        pass
    _npy(tmp_path, n=8192)  # the file changes between two reads of it
    with read(path) as q, pytest.raises(SealError) as e:
        seal(Written({"v": concat(Ref(p, 0, 0, 4), Ref(q, 0, 0, 4))}), [p, q])
    assert e.value.code == "inputs"


def test_seal_refuses_a_placement_of_no_bytes_entry(tmp_path):
    with read(_npy(tmp_path)) as p:
        w = Written({"v": Ref(p, 0, 0, 4)})
        w.at_open["v"] = True  # placed after it was set: a placement of no bytes entry
        with pytest.raises(SealError) as e:
            seal(w, [p])
    assert e.value.code == "open"


def test_seal_refuses_a_payload_past_the_limit_with_its_checksums(tmp_path):
    with read(_npy(tmp_path, n=20000), checksums=True) as p, pytest.raises(SealError) as e:
        seal(Written({"v": concat(*(Ref(p, 0, 2 * k, 1) for k in range(7000)))}), [p])
    assert e.value.code == "checksums"


def test_seal_refuses_before_it_fails(tmp_path):
    """A value past the limit only with its checksums fails the call only when no check refuses the
    output: a placement of no bytes entry is the refusal."""
    with read(_npy(tmp_path, n=20000), checksums=True) as p:
        w = Written({"v": concat(*(Ref(p, 0, 2 * k, 1) for k in range(7000)))})
        w.at_open["v"] = True
        with pytest.raises(SealError) as e:
            seal(w, [p])
    assert e.value.code == "open"


def test_seal_fails_an_archive_past_its_limits_only_with_its_checksums(tmp_path):
    """An archive within its policy's format entries without checksums, and past them with each
    checksum at its largest, fails as a payload past the limit with them does."""
    def written(p):
        return Written({f"v{k}": Ref(p, 0, k % 4000, 1) for k in range(20000)})

    with read(_npy(tmp_path)) as p:
        store = seal(written(p), [p])
        # its largest format entry without checksums, which the archive then just fits
        _, _, sizes = store._write_vzip(cast("BinaryIO", _Counting()), store._sources, mirror_refs=True,
                                        page_size=PAGE_SIZE, compress=False)
        most = max(sizes.values())
        seal(written(p), [p], policy=Policy(max_format_entry=most))
    with read(_npy(tmp_path), checksums=True) as p, pytest.raises(SealError) as e:
        seal(written(p), [p], policy=Policy(max_format_entry=most))
    assert e.value.code == "checksums"


def test_seal_refuses_the_built_in_output_past_the_limit_with_its_checksums():
    """`read` with checksums reads an input whose built-in output passes the limit only with them,
    which `zarrify` fails: a caller may build another output, and `seal` refuses that one."""
    with read(str(paths.of("nd2").fixtures / "nd2_edge_tall_padded.nd2"), checksums=True) as p:
        assert seal(Written({"v": Ref(p, 0, 0, 16)}), [p]).sources[0].size == p.sources[0].size
        with pytest.raises(SealError) as e:
            seal(project(p).written, [p])
    assert (e.value.code, e.value.key) == ("checksums", "0/0/c/0/0")


def test_build_reads_its_inputs_past_a_readers_get_limits(tmp_path):
    """`Parsed.bytes` and `seal`'s checksums read the input under its policy's pins and hosts, but
    not its limits on one `get`: those are a reader's (spec §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 5)."""
    data = _npy(tmp_path).read_bytes()
    with read(tmp_path / "x.npy", checksums=True, policy=Policy(max_reads=0, max_get_bytes=16)) as p:
        assert p.bytes((0, 0, 4000)) == data[:4000]
        sealed = seal(Written({"v": Ref(p, 0, 0, 4000)}), [p], policy=Policy())
    assert sealed.get("v") == data[:4000]


def test_seal_refuses_a_ref_past_the_largest_range(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 1 << 63, 1 << 63)}), [p])
    assert e.value.code == "range"


def test_seal_refuses_inputs_read_under_different_policies(tmp_path):
    with read(_npy(tmp_path)) as p, read(_npy(tmp_path, "y.npy"), policy=Policy(max_reads=10)) as q, \
            pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4)}), [p, q])
    assert e.value.code == "inputs"


def test_seal_refuses_inputs_read_with_different_registries(tmp_path):
    with read(_npy(tmp_path)) as p, read(_npy(tmp_path, "y.npy"), registry={}) as q, \
            pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4)}), [p, q])
    assert e.value.code == "inputs"


def test_seal_refuses_a_source_url_that_is_no_uri_reference(tmp_path):
    with read(_npy(tmp_path), "https://example.org/a b.npy") as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 1)}), [p])
    assert e.value.code == "inputs"


def test_seal_refuses_two_files_named_by_one_url(tmp_path):
    url = "https://example.org/f.npy"
    with read(_npy(tmp_path), url) as p, read(_npy(tmp_path, "y.npy"), url) as q, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4), "w": Ref(q, 0, 0, 4)}), [p, q])
    assert e.value.code == "inputs"


def test_seal_refuses_a_closed_input_read_with_checksums(tmp_path):
    p = read(_npy(tmp_path), checksums=True)
    p.close()
    with pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4)}), [p])
    assert e.value.code == "inputs"


def test_seal_refuses_a_malformed_part(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Zeros(-1)}), [p])
    assert e.value.code == "value"


def test_seal_refuses_an_entry_that_is_not_bytes_or_a_value(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal({"v": 5}, [p])
    assert e.value.code == "value"


def test_seal_refuses_a_source_the_input_does_not_have(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 1, 0, 4)}), [p])
    assert e.value.code == "range"


def test_seal_refuses_a_data_part_outside_its_data(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Data(b"abc", 10)}), [p])
    assert e.value.code == "range"


def test_seal_refuses_data_that_is_not_bytes(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Literal("abc")}), [p])  # type: ignore[arg-type]
    assert e.value.code == "value"


def test_seal_refuses_a_source_of_unknown_size(tmp_path):
    with read(_npy(tmp_path)) as p:
        p.sources = (dataclasses.replace(p.sources[0], size=None),)
        with pytest.raises(SealError) as e:
            seal(Written({"v": Ref(p, 0, 0, 4)}), [p])
    assert e.value.code == "range"


def test_seal_refuses_an_input_that_is_not_parsed():
    with pytest.raises(SealError) as e:
        seal(Written({"v": b"x"}), [object()])  # type: ignore[list-item]
    assert e.value.code == "inputs"


def test_seal_refuses_an_input_given_twice(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4)}), [p, p])
    assert e.value.code == "inputs"


def test_seal_refuses_more_than_a_reader_reads_at_open(tmp_path, monkeypatch):
    monkeypatch.setattr(seal_module, "MAX_OPEN", 8)
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"zarr.json": b"{" + b" " * 16 + b"}"}), [p])
    assert e.value.code == "open"


@pytest.mark.parametrize("n", [(256 << 20) + 1, 1 << 70])
def test_seal_refuses_a_zero_source_past_a_source_table(tmp_path, n):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Zeros(n)}), [p])
    assert e.value.code == "archive"


@pytest.mark.parametrize("error", [OSError("the source went away"), ResolutionError("the source went away")],
                         ids=["unreadable", "changed-under-its-pin"])
def test_seal_refuses_a_range_it_cannot_read_to_checksum(tmp_path, monkeypatch, error):
    """A read that fails as the system's does, or as the reader's does for a source that is no
    longer what its pin says (a file cut short after it was read)."""
    async def unread(_self, _key):
        raise error

    # the read is made to fail, not the file cut short: an open input holds a local file mapped,
    # and Windows refuses to shrink a mapped file
    monkeypatch.setattr(refkv.ReferenceStore, "get_async", unread)
    with read(_npy(tmp_path), checksums=True) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 100, 4)}), [p])
    assert e.value.code == "checksums"
    assert "the source went away" in str(e.value)


def test_a_store_named_by_a_url_is_read_where_it_was_opened(tmp_path):
    """A file read with its siblings, named under another URL, reads them where `read` opened them."""
    for f in paths.of("nrrd").fixtures.glob("nrrd_detached_raw.*"):
        (tmp_path / f.name).write_bytes(f.read_bytes())
    nhdr = tmp_path / "nrrd_detached_raw.nhdr"
    with read(nhdr, "https://example.invalid/data/nrrd_detached_raw.nhdr") as p:
        assert (p.sources[0].url or "").startswith("https://example.invalid/")  # how the output names them
        k = next(k for k, s in enumerate(p.sources) if (s.url or "").endswith(".raw"))
        assert p.bytes((k, 0, 16)) == (tmp_path / "nrrd_detached_raw.raw").read_bytes()[:16]


def test_seal_refuses_an_output_that_is_not_a_mapping(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal([("v", b"x")], [p])  # type: ignore[arg-type]
    assert e.value.code == "value"


def test_seal_refuses_a_policy_that_is_not_a_policy(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": b"x"}), [p], policy="x")  # type: ignore[arg-type]
    assert e.value.code == "inputs"


def test_seal_refuses_info_that_is_not_a_mapping(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": b"x"}), [p], info=[1])  # type: ignore[arg-type]
    assert e.value.code == "inputs"


def test_seal_refuses_a_ref_of_no_natural_offset(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, -1, 4)}), [p])
    assert e.value.code == "value"


def test_seal_refuses_a_source_table_past_what_a_reader_reads(tmp_path, monkeypatch):
    monkeypatch.setattr(seal_module, "MAX_OPEN", 8)
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 1)}), [p])
    assert e.value.code == "archive"


def test_a_relative_input_reads_the_file_read_opened(tmp_path, monkeypatch):
    """An input read by a relative path reads that file after the working directory changes, and
    two inputs of one relative path in two directories are two sources."""
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    np.save(tmp_path / "a" / "x.npy", np.full(64, 1, dtype=np.uint8))
    np.save(tmp_path / "b" / "x.npy", np.full(64, 2, dtype=np.uint8))
    monkeypatch.chdir(tmp_path / "a")
    p = read("x.npy")
    monkeypatch.chdir(tmp_path / "b")
    q = read("x.npy")
    assert p.bytes((0, 130, 1)) == b"\x01"
    with pytest.raises(SealError) as e:  # one URL naming two files
        seal(Written({"a": Ref(p, 0, 130, 1), "b": Ref(q, 0, 130, 1)}), [p, q])
    assert e.value.code == "inputs"
    p.close()
    q.close()


def test_seal_refuses_a_registry_the_store_cannot_take(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": b"x"}), [p], registry="x")  # type: ignore[arg-type]
    assert e.value.code == "inputs"


def test_seal_refuses_a_data_part_of_no_natural_offset(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Data(b"abc", -1, 1)}), [p])
    assert e.value.code == "value"


def test_seal_refuses_shared_data_that_is_not_bytes(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Shared("abc")}), [p])  # type: ignore[arg-type]
    assert e.value.code == "value"


def test_seal_refuses_keys_past_what_a_reader_reads_at_open(monkeypatch):
    monkeypatch.setattr(seal_module, "MAX_OPEN", 8)
    w = Written({"a-long-key": b"x"}, at_open={"a-long-key": False})
    with pytest.raises(SealError) as e:
        seal(w, [])
    assert e.value.code == "archive"


def test_seal_refuses_more_sources_than_its_policy_allows(tmp_path):
    with read(_npy(tmp_path), policy=Policy(max_sources=2)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": concat(Ref(p, 0, 0, 1), Shared(b"a"), Shared(b"b"))}), [p])
    assert e.value.code == "archive"


def test_seal_refuses_a_source_table_past_its_policys_format_entry(tmp_path):
    with read(_npy(tmp_path), policy=Policy(max_format_entry=4096)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Shared(bytes(range(256)) * 64)}), [p])
    assert e.value.code == "archive"


def test_seal_refuses_a_source_its_policy_refuses(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(SealError) as e:
        seal(Written({"v": Ref(p, 0, 0, 4)}), [p], policy=Policy(prefixes=("https://data.example/",)))
    assert e.value.code == "inputs"


def test_seal_refuses_inputs_that_are_not_a_sequence():
    with pytest.raises(SealError) as e:
        seal(Written({"v": b"x"}), 5)  # type: ignore[arg-type]
    assert e.value.code == "inputs"


def test_seal_refuses_a_checksum_it_cannot_read_on_refkvs_own_loop(tmp_path):
    """seal blocks to checksum; on refkv's own event loop that is a SealError, not a hang."""
    with read(_npy(tmp_path), checksums=True) as p:
        async def sealing():
            return seal(Written({"v": Ref(p, 0, 0, 4)}), [p])
        with pytest.raises(SealError) as e:
            _sync.run(sealing())
    assert e.value.code == "checksums"


# ---- what the other tools refuse: one test each

def test_element_at_refuses_a_source_the_input_does_not_have(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(KeyError):
        p.element_at(5, 0)


def test_bytes_of_nothing_is_a_type_error(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(TypeError):
        p.bytes()  # type: ignore[call-overload]


def test_a_value_has_parts():
    with pytest.raises(ValueError, match="at least one part"):
        Value(())


def test_a_value_is_made_of_parts():
    with pytest.raises(TypeError, match="parts"):
        value(5)  # type: ignore[arg-type]


def test_reference_refuses_an_alias_of_a_struct():
    with (read(paths.fixture("tiff/edge_shared_tables.tif")) as p,
          pytest.raises(ValueError, match="no bytes of its own")):
        p.reference(p.ir.index("ifds/2/strips"))


def test_reference_refuses_a_chunk_whose_form_skips_filters():
    with read(paths.fixture("hdf5/hdf5_masks.h5")) as p, pytest.raises(ValueError, match="skips filters"):
        p.reference(p.ir.index("objects/2/chunks/0"))


def test_bytes_refuses_an_element_in_a_derived_space():
    with read(paths.fixture("fits/fits_gzip_image.fits.gz")) as p, pytest.raises(ValueError, match="derived space"):
        p.bytes(p.ir.index("stream/hdus/0/data"))  # in the inflated stream, its bytes not kept


def test_bytes_counts_what_the_reader_fetches(tmp_path):
    """Ranges read together count against max_bytes as the reader merges them, the bytes between
    them included."""
    with read(_npy(tmp_path, n=1 << 17), max_bytes=1000) as p, pytest.raises(ValueError, match="max_bytes"):
        p.bytes((0, 200, 1), (0, 60000, 1))


def test_bytes_refuses_a_malformed_range(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(TypeError):
        p.bytes((0, 1.5, 2))  # type: ignore[arg-type]


def test_bytes_refuses_a_range_past_its_source(tmp_path):
    with read(_npy(tmp_path), max_bytes=1 << 31) as p, pytest.raises(ValueError, match="past its"):
        p.bytes((0, 0, 1 << 30))


def test_reference_refuses_a_member_the_element_does_not_have():
    with read(paths.fixture("tiff/strips_uint8.tif")) as p, pytest.raises(KeyError):
        p.reference(p.ir.index("ifds/0/strips"), member=10**6)


def test_an_array_of_a_type_whose_zero_is_unknown_needs_its_fill_value():
    with pytest.raises(ValueError, match="no zero"):
        Array([2], "string", [2], [{"name": "vlen-utf8"}], {}).document()


def test_bytes_refuses_past_max_bytes(tmp_path):
    with read(_npy(tmp_path), max_bytes=10) as p, pytest.raises(ValueError, match="max_bytes"):
        p.bytes((0, 0, 11))


def test_span_refuses_a_node(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(ValueError, match="no bytes of its own"):
        p.span(0)


def test_an_array_of_a_data_type_that_is_neither_a_name_nor_an_object():
    with pytest.raises(TypeError, match="data type"):
        Array([2], 5, [2], [{"name": "bytes"}], {}).document()  # type: ignore[arg-type]


def test_read_refuses_an_input_whose_run_keeps_no_ir():
    with pytest.raises(ValueError, match="keeps no IR"):
        read(str(min(p for p in paths.of("dicom_series").fixtures.iterdir() if p.is_dir())) + "/",
             "https://example.invalid/series/")


def test_bytes_refuses_a_decoded_value_in_a_derived_space():
    """An element whose kept bytes are a decoded value (unescaped XML text), not its own, has no bytes."""
    with read(paths.fixture("nd2/nd2_streams.nd2")) as p, pytest.raises(ValueError, match="derived space"):
        p.bytes(p.ir.index("chunks/CustomDataVar|AppInfo_V1_0!/xml/variant/no_name/Version"))


def test_bytes_refuses_a_range_of_no_source(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(KeyError):
        p.bytes((5, 0, 1))


@pytest.mark.parametrize("name", ["g.grib2", "g~.grib2", "g~0.grib2", "g%7E.grib2"])
def test_source_of_finds_an_object_by_its_key(tmp_path, name):
    """A store's objects are found by the keys the run listed, which the IR's names may escape."""
    f = tmp_path / name
    f.write_bytes(paths.fixture("grib/grib_ccsds.grib2").read_bytes())
    with read(f, scope=tmp_path) as p:
        stored = p.ir.stored_arrays()
        units = [u for k, a in enumerate(stored.arrays) if a.grid is not None for u in p.ir.units(k)]
        assert units
        for u in units:
            assert u.element is not None
            assert p.key_of(p.source_of(u.element)) == name
            assert all(part.source == 0 for part in p.unit(u).parts if isinstance(part, Ref))
            assert p.element_at(0, p.ir.extent(u.element)[0]) is not None


def test_source_of_refuses_an_element_in_no_object():
    url = "https://example.invalid/zarr2_codecs/"
    with read(str(paths.fixture("zarr2/zarr2_codecs")) + "/", url) as p, pytest.raises(ValueError, match="no object"):
        p.source_of(0)


def test_an_array_of_an_object_data_type_whose_zero_is_unknown_needs_its_fill_value():
    with pytest.raises(ValueError, match="no zero"):
        Array([2], {"name": "foo"}, [2], [{"name": "bytes"}], {}).document()


def test_reference_refuses_a_node(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(ValueError, match="no bytes of its own"):
        p.reference(0)


def test_an_element_the_ir_does_not_have_is_a_key_error(tmp_path):
    with read(_npy(tmp_path)) as p, pytest.raises(KeyError):
        p.span(len(p.ir))


def test_a_closed_input_reads_nothing(tmp_path):
    p = read(_npy(tmp_path))
    p.close()
    with pytest.raises(ValueError, match="closed"):
        p.bytes((0, 0, 1))


def test_cut_refuses_bounds_outside_the_value():
    with pytest.raises(ValueError, match="not within"):
        cut(Literal(b"abc"), 1, 4)


def test_concat_refuses_no_values():
    with pytest.raises(ValueError, match="no values"):
        concat()


def test_a_value_holds_parts_only():
    with pytest.raises(TypeError, match="parts"):
        Value((b"bytes",))  # type: ignore[arg-type]


@pytest.mark.parametrize(("fixture", "path", "attributes", "separator"), [
    ("zarr3/zarr3_hierarchy.zip", "a", {"units": "m"}, "/"),
    ("zarr3/zarr3_hierarchy.zip", "g/dot", None, "."),
    ("zarr2/zarr2_root_array_objects/", "", None, "."),  # a root array, refkv_source below it
])
def test_project_arrays_keep_their_documents(fixture, path, attributes, separator):
    """An array of the built-in output, written again from `Projected.array`, keeps its attributes
    and its chunk key encoding, so its chunks keep their keys; a root array's chunks are its own."""
    url = f"https://example.invalid/{fixture}" if fixture.endswith("/") else None
    with read(str(paths.fixture(fixture)) + ("/" if url else ""), url) as p:
        pr = project(p)
        doc_key = f"{path}/zarr.json" if path else "zarr.json"
        original = json.loads(pr.written[doc_key])  # type: ignore[arg-type]
        again = pr.array(path).entries(to=path)
        doc = json.loads(again[doc_key])  # type: ignore[arg-type]
        assert doc["attributes"] == original["attributes"]
        if attributes is not None:
            assert attributes.items() <= doc["attributes"].items()
        assert doc["chunk_key_encoding"]["configuration"]["separator"] == separator
        assert {k for k in again if k != doc_key} <= set(pr.written)
        assert not any(k.startswith("refkv_source/") for k in again)
        assert {k: v for k, v in doc.items() if k != "attributes"} == {
            k: v for k, v in original.items() if k != "attributes"}  # every member, storage_transformers too


@pytest.mark.parametrize(("data_type", "zero"), [("uint8", 0), ("float32", 0.0), ("complex64", [0.0, 0.0]),
                                                 ("bool", False), ("r16", [0, 0])])
def test_array_documents(data_type, zero):
    """`Array.document` and `entries` write a Zarr v3 document a reader parses, its fill value the
    data type's zero when none is given, and its chunks at their keys."""
    a = Array([2], data_type, [2], [{"name": "bytes"}], {(0,): Literal(b"..")})
    doc = json.loads(a.entries(to="x")["x/zarr.json"])  # type: ignore[arg-type]
    assert doc["node_type"] == "array"
    assert doc["chunk_grid"]["configuration"]["chunk_shape"] == [2]
    assert doc["fill_value"] == zero
    assert "x/c/0" in a.entries(to="x")
