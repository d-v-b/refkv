"""The documentation's examples: each one a file that runs, quoted verbatim by its page."""

import io
import json
import math
import re
import runpy
import struct
import zipfile
from typing import Any

import numcodecs
import numpy as np
import paths
import pytest
import tifffile
import zarr
from zarr.codecs import BytesCodec, Crc32cCodec, GzipCodec, ShardingCodec, ZstdCodec

import refkv
import refkv.zarr
from refkv.build import read
from refkv.formats.tiff.write import entry, head
from refkv.uri import path_reference
from refkv.zarrify import zarrify

DOCS = paths.DOCS
INCLUDE = re.compile(r"<!-- include: (\S+) -->\n```\w*\n(.*?)^```$", re.DOTALL | re.MULTILINE)


def test_pages_quote_their_examples_verbatim():
    """Every `<!-- include: path -->` marker is followed by a code block that is the
    file at `path` (relative to the page), byte for byte, and the file compiles."""
    found = {}
    for page in DOCS.rglob("*.md"):
        for path, block in INCLUDE.findall(page.read_text()):
            example = (page.parent / path).resolve()
            source = example.read_text()
            assert block == source, f"{page.name} quotes {path}, which has changed"
            compile(source, str(example), "exec")
            found[example.relative_to(DOCS).as_posix()] = page.name
    assert found.get("examples/oisst.py") == "virtual-datasets.md"
    assert found.get("examples/tiff_stack.py") == "tiff-stack.md"
    assert found.get("examples/tiff_concat.py") == "tiff-concat.md"
    assert found.get("examples/refkv_parser.py") == "virtual-datasets.md"
    assert found.get("examples/zarr_to_tiff.py") == "zarr-to-tiff.md"
    assert found.get("examples/manifest_audit.py") == "manifest-audit.md"


def test_refkv_parser_example_runs(tmp_path, monkeypatch, capsys):
    """examples/refkv_parser.py opens its netCDF file through RefkvParser and finds its values."""
    monkeypatch.chdir(tmp_path)
    runpy.run_path(str(DOCS / "examples" / "refkv_parser.py"), run_name="__main__")
    assert "the virtual dataset's values equal the file's" in capsys.readouterr().out


def test_tiff_stack_example_runs(tmp_path, monkeypatch, capsys):
    """examples/tiff_stack.py writes its synthetic stack, saves the sidecar, and finds every
    plane equal to its file, also after the directory moves (from a path with a space, which a
    source URL percent-encodes, and parentheses, which it writes as they are and its policy's
    `Path.as_uri()` prefix percent-encodes)."""
    tmp_path = tmp_path / "a (b)"
    tmp_path.mkdir()
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("sys.argv", ["tiff_stack.py"])
    runpy.run_path(str(DOCS / "examples" / "tiff_stack.py"), run_name="__main__")
    assert "all 24 planes match their files" in capsys.readouterr().out
    (tmp_path / "tiff_stack").rename(tmp_path / "moved")
    policy = refkv.Policy(prefixes=((tmp_path / "moved").as_uri() + "/",))
    zs = refkv.zarr.open(str(tmp_path / "moved" / "stack.vzip"), policy=policy)
    image = zarr.open_group(zs, mode="r").get_array("0")
    assert image.shape == (24, 256, 256)
    assert np.asarray(image[23]).any()


def test_tiff_stack_rejects_a_different_layout(tmp_path):
    """Files whose arrays differ in shape cannot be stacked."""
    example = runpy.run_path(str(DOCS / "examples" / "tiff_stack.py"))
    tifffile.imwrite(tmp_path / "a.tif", np.zeros((64, 64), np.uint16))
    tifffile.imwrite(tmp_path / "b.tif", np.zeros((64, 32), np.uint16))
    stores = [zarrify(str(tmp_path / n)) for n in ("a.tif", "b.tif")]
    with pytest.raises(ValueError, match=r"b\.tif: array '0' differs from a\.tif's"):
        example["stack"](stores, ["a.tif", "b.tif"])


def test_tiff_concat_example_runs(tmp_path, monkeypatch, capsys):
    """examples/tiff_concat.py writes its synthetic stack, saves the sidecar, and finds every
    page equal to its file, also after the directory moves (from a path with a space, which a
    source URL percent-encodes, and parentheses, which it writes as they are and its policy's
    `Path.as_uri()` prefix percent-encodes)."""
    tmp_path = tmp_path / "a (b)"
    tmp_path.mkdir()
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("sys.argv", ["tiff_concat.py"])
    runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"), run_name="__main__")
    assert "all 24 pages match their files" in capsys.readouterr().out
    (tmp_path / "tiff_concat").rename(tmp_path / "moved")
    policy = refkv.Policy(prefixes=((tmp_path / "moved").as_uri() + "/",))
    data = refkv.open(str(tmp_path / "moved" / "stack.vzip"), policy=policy).get("stack.tif")
    assert data is not None
    assert tifffile.imread(io.BytesIO(data), key=23).any()


@pytest.fixture
def manifest_audit() -> dict[str, Any]:
    """examples/manifest_audit.py's functions, where DuckDB and polars are installed: the example
    declares them in its own script metadata, and refkv's environments do not install them."""
    pytest.importorskip("duckdb")
    pytest.importorskip("polars")
    return runpy.run_path(str(DOCS / "examples" / "manifest_audit.py"))


@pytest.mark.usefixtures("manifest_audit")
def test_manifest_audit_example_runs(tmp_path, monkeypatch, capsys):
    """examples/manifest_audit.py writes its three inputs and audits them."""
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("sys.argv", ["manifest_audit.py"])
    runpy.run_path(str(DOCS / "examples" / "manifest_audit.py"), run_name="__main__")
    assert "7 chunks, 7 ranges from 6 objects" in capsys.readouterr().out


def test_manifest_audit_finds_what_every_chunk_fetches(manifest_audit, tmp_path):
    """What a reader of every chunk fetches from each object, with its URL and size: from the
    inputs the example writes, the .npy file's one range, the .npz archive's two deflated streams,
    and the whole of each of the Zarr store's four chunk objects; a codec's place, fetched once
    however many chunks name it (a TIFF's JPEG tables); and ranges that overlap, each byte of them
    covered once (a compressed FITS image's tiles, which its table's heap, an array too, holds)."""
    npy, npz, store = manifest_audit["write_inputs"](tmp_path / "in")
    found = {}
    for location in (npy, npz, store):
        chunks, objects = manifest_audit["audit"](location)
        assert set(chunks.column("input").to_pylist()) == set(objects.get_column("input").to_list()) == {location}
        found[location] = (chunks.num_rows, objects.select("url", "size", "ranges", "covered").rows())
    assert found[npy] == (1, [(path_reference(npy), 80_128, 1, 80_000)])
    assert found[npz][0] == 2
    [(url, _, ranges, _)] = found[npz][1]
    assert (url, ranges) == (path_reference(npz), 2)
    count, objects = found[store]
    assert count == 4
    assert [url.rsplit("/", 2)[1:] for url, _, _, _ in objects] == [["t", k] for k in ("0.0", "0.1", "1.0", "1.1")]
    assert all(url.startswith("file:") and size == covered and ranges == 1 for url, size, ranges, covered in objects)

    tiff = str(paths.of("tiff").fixtures / "jpeg_aperio_rgb.tif")
    chunks, objects = manifest_audit["audit"](tiff)
    [tables] = {tuple(codec["places"]["tables"].values()) for text in chunks.column("codecs").to_pylist()
                for codec in json.loads(text) if "tables" in codec["places"]}
    fetched = manifest_audit["fetches"](manifest_audit["pl"].DataFrame(chunks)).rows()
    assert tables in fetched
    assert len(fetched) == objects.get_column("ranges").item() == chunks.num_rows + 1

    fits = str(paths.of("fits").fixtures / "fits_comp_chunk_rows.fits")
    chunks, objects = manifest_audit["audit"](fits)
    ranges = sorted(manifest_audit["fetches"](manifest_audit["pl"].DataFrame(chunks)).select("start", "length").rows())
    union, end = 0, 0
    for start, length in ranges:
        union += max(0, start + length - max(start, end))
        end = max(end, start + length)
    assert union < sum(length for _, length in ranges)
    assert objects.get_column("covered").to_list() == [union]


def _pages(files):
    """Every page of the TIFF files `files`, in order, as arrays."""
    pages = []
    for path in files:
        with tifffile.TiffFile(path) as tf:
            pages += [page.asarray() for page in tf.pages]
    return pages


def _descriptions(tf):
    """Each page's ImageDescription values, in the order of its entries."""
    return [[t.value for t in page.tags if t.code == 270] for page in tf.pages]


def test_tiff_concat_keeps_a_page_of_no_strips(tmp_path):
    """A page whose StripOffsets and StripByteCounts have no values, which tifffile reads as an
    empty plane, is copied as one: the stack reads back as the inputs do."""
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    shape = [entry(256, 3, [4], "<"), entry(258, 3, [8], "<"), entry(259, 3, [1], "<"), entry(262, 3, [1], "<")]
    (tmp_path / "a.tif").write_bytes(head([[*shape, entry(257, 3, [0], "<"), entry(273, 4, [], "<"),
                                            entry(279, 4, [], "<")]], "<"))
    tifffile.imwrite(tmp_path / "b.tif", np.arange(16, dtype=np.uint8).reshape(4, 4))
    files = [tmp_path / "a.tif", tmp_path / "b.tif"]
    example["concat"](files).save_vzip(tmp_path / "stack.vzip")
    policy = refkv.Policy(prefixes=(tmp_path.as_uri() + "/",))
    data = refkv.open(str(tmp_path / "stack.vzip"), policy=policy).get("stack.tif")
    assert data is not None
    with tifffile.TiffFile(io.BytesIO(data)) as tf:
        assert [page.shape for page in tf.pages] == [(0, 4), (4, 4)]
        got = [page.asarray() for page in tf.pages]
    for g, e in zip(got, _pages(files), strict=True):
        np.testing.assert_array_equal(g, e)


@pytest.mark.parametrize("byteorder", ["<", ">"])
def test_tiff_concat_keeps_every_page(tmp_path, byteorder):
    """The stack's pages are the inputs' pages, in order, whatever their coding: strips of
    several rows, tiles, zlib, a predictor, RGB, floats, several pages in one file (written
    together, so their strips are contiguous, or appended, so they are not), and tags whose
    values are not inline. A page's repeated ImageDescription keeps its entries' order."""
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    rng = np.random.default_rng(0)
    plane = rng.integers(0, 4000, (64, 96), dtype=np.uint16)
    inputs: dict[str, tuple[np.ndarray, dict[str, Any]]] = {
        "a": (plane, {}),
        "b": (plane, {"rowsperstrip": 7, "compression": "zlib", "predictor": True}),
        "c": (plane, {"tile": (32, 32)}),
        "d": (rng.integers(0, 255, (64, 96, 3), dtype=np.uint8), {"photometric": "rgb", "compression": "zlib"}),
        "e": (rng.random((3, 64, 96), dtype=np.float32), {"description": "three planes " * 10}),
    }
    files = []
    for name, (array, options) in inputs.items():
        files.append(tmp_path / f"{name}.tif")
        kwargs: dict[str, Any] = {"photometric": "minisblack", **options}
        tifffile.imwrite(files[-1], array, byteorder=byteorder, **kwargs)
    files.append(tmp_path / "f.tif")
    for z in range(3):
        tifffile.imwrite(files[-1], plane + z, byteorder=byteorder, append=True)

    example["concat"](files).save_vzip(tmp_path / "stack.vzip")
    policy = refkv.Policy(prefixes=(tmp_path.as_uri() + "/",))
    data = refkv.open(str(tmp_path / "stack.vzip"), policy=policy).get("stack.tif")
    assert data is not None
    with tifffile.TiffFile(io.BytesIO(data)) as tf:
        assert tf.byteorder == byteorder
        got = [page.asarray() for page in tf.pages]
        descriptions = _descriptions(tf)
    expected = _pages(files)
    assert len(got) == len(expected) == 10
    wanted = []
    for path in files:
        with tifffile.TiffFile(path) as tf:
            wanted += _descriptions(tf)
    assert descriptions == wanted
    assert any(len(d) == 2 for d in wanted)  # tifffile writes the description it is given, then its own
    for g, e in zip(got, expected, strict=True):
        np.testing.assert_array_equal(g, e)


def _handmade(path, entries):
    """A little-endian classic TIFF of one IFD, whose entries are LONGs: `entries` maps a tag
    to its value."""
    ifd = struct.pack("<H", len(entries))
    ifd += b"".join(struct.pack("<HHII", tag, 4, 1, v) for tag, v in sorted(entries.items()))
    path.write_bytes(b"II*\0" + struct.pack("<I", 8) + ifd + struct.pack("<I", 0) + bytes(16))
    return path


# a 4 x 4 8-bit grayscale image, without its strips
_IMAGE = {256: 4, 257: 4, 258: 8, 262: 1}


def test_tiff_concat_rejects_no_files():
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    with pytest.raises(ValueError, match="no TIFF files"):
        example["concat"]([])


def test_tiff_concat_rejects_more_files_than_a_reader_reads(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    with pytest.raises(ValueError, match=r"1025 files: .* at most 1024 reads"):
        example["concat"]([tmp_path / f"{i}.tif" for i in range(1025)])  # refused before any is read


def test_tiff_concat_rejects_a_bigtiff(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    tifffile.imwrite(tmp_path / "a.tif", np.zeros((4, 4), np.uint8), bigtiff=True)
    with pytest.raises(ValueError, match=r"a\.tif: a BigTIFF file"):
        example["concat"]([tmp_path / "a.tif"])


def test_tiff_concat_rejects_mixed_byte_orders(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    tifffile.imwrite(tmp_path / "a.tif", np.zeros((4, 4), np.uint8), byteorder="<")
    tifffile.imwrite(tmp_path / "b.tif", np.zeros((4, 4), np.uint8), byteorder=">")
    with pytest.raises(ValueError, match=r"b\.tif: byte order '>', not the first file's '<'"):
        example["concat"]([tmp_path / "a.tif", tmp_path / "b.tif"])


def test_tiff_concat_rejects_a_page_without_strips_or_tiles(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    with pytest.raises(ValueError, match=r"a\.tif, page 0: no strips or tiles"):
        example["concat"]([_handmade(tmp_path / "a.tif", _IMAGE)])


def test_tiff_concat_rejects_an_old_style_jpeg_page(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    page = {**_IMAGE, 259: 6, 273: 0, 278: 4, 279: 16, 513: 8, 514: 8}
    with pytest.raises(ValueError, match=r"a\.tif, page 0: an old-style JPEG page"):
        example["concat"]([_handmade(tmp_path / "a.tif", page)])


def test_tiff_concat_rejects_a_stack_of_4_gib(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "tiff_concat.py"))
    page = {**_IMAGE, 273: 0, 278: 4, 279: 2**32 - 16}  # a strip's byte count, not its bytes
    with pytest.raises(ValueError, match="4 GiB or more"):
        example["concat"]([_handmade(tmp_path / "a.tif", page)])


def test_zarr_to_tiff_example_runs(tmp_path, monkeypatch, capsys):
    """examples/zarr_to_tiff.py writes its three stores, saves each one's sidecar, and finds each TIFF
    equal to its array, also after the directory moves (from a path with a space and parentheses, as
    for tiff_concat); and, given a store and an array's path in it, does the same for that array."""
    tmp_path = tmp_path / "a (b)"
    tmp_path.mkdir()
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("sys.argv", ["zarr_to_tiff.py"])
    runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"), run_name="__main__")
    out = capsys.readouterr().out
    for name in ("v2", "v3", "sharded"):
        assert f"{name}.tif equals the Zarr array, byte for byte" in out
    (tmp_path / "zarr_to_tiff").rename(tmp_path / "moved")
    policy = refkv.Policy(prefixes=((tmp_path / "moved").as_uri() + "/",))
    data = refkv.open(str(tmp_path / "moved" / "v3.vzip"), policy=policy).get("v3.tif")
    assert data is not None
    assert tifffile.imread(io.BytesIO(data)).shape == (5, 300, 200)

    group = zarr.open_group(tmp_path / "group.zarr", mode="w", zarr_format=3)
    group.create_array("images/a", data=np.arange(64 * 48, dtype="<u2").reshape(64, 48), chunks=(32, 16))
    group.create_array("b", data=np.zeros((16, 16), "u1"), chunks=(16, 16))
    monkeypatch.setattr("sys.argv", ["zarr_to_tiff.py", str(tmp_path / "group.zarr"), "images/a"])
    runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"), run_name="__main__")
    assert "group_images_a.tif equals the Zarr array, byte for byte" in capsys.readouterr().out


def _zarr_tiff(path, array, **options):
    """The TIFF the example makes of a Zarr store at `path` of `array`, written by zarr-python with
    `options`, read back with refkv, as tifffile reads it: its pages stacked, its byte order, and how
    many of the array's chunks the store leaves out."""
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    z = zarr.create_array(path, shape=array.shape, dtype=array.dtype, **options)
    z[...] = array
    example["tiff"](str(path), name="a.tif").save_vzip(path.with_suffix(".vzip"))
    with read(str(path)) as parsed:
        (a,) = parsed.ir.stored_arrays().arrays
        held = example["chunks_of"](parsed, a)
    grid = [-(-n // c) for n, c in zip(array.shape, example["unit_shape"](a), strict=True)]  # tiles, not shards
    left_out = math.prod(grid) - len(held)
    policy = refkv.Policy(prefixes=(path.parent.as_uri() + "/",))
    data = refkv.open(str(path.with_suffix(".vzip")), policy=policy).get("a.tif")
    assert data is not None
    with tifffile.TiffFile(io.BytesIO(data)) as tf:
        return np.stack([page.asarray() for page in tf.pages]).reshape(array.shape), tf.byteorder, left_out


_RNG = np.random.default_rng(0)
_PLANE = _RNG.integers(0, 4000, (100, 70))


@pytest.mark.parametrize(("dtype", "options"), [
    (">u2", {"zarr_format": 2, "chunks": (32, 48), "compressors": numcodecs.Zlib(level=1)}),
    ("<f8", {"zarr_format": 2, "chunks": (32, 32), "compressors": None, "fill_value": 1.5}),
    ("|i1", {"zarr_format": 2, "chunks": (16, 64), "compressors": numcodecs.Zstd()}),
    ("<i4", {"zarr_format": 3, "chunks": (64, 16), "compressors": ZstdCodec(), "fill_value": 5}),
    (">f2", {"zarr_format": 3, "chunks": (32, 32), "serializer": BytesCodec(endian="big"), "compressors": None}),
    ("<u8", {"zarr_format": 3, "shards": (64, 96), "chunks": (32, 48), "compressors": ZstdCodec(), "fill_value": 3}),
    (">i2", {"zarr_format": 3, "shards": (32, 32), "chunks": (16, 16), "serializer": BytesCodec(endian="big"),
             "compressors": None, "fill_value": -2}),
])
@pytest.mark.parametrize("planes", [0, 3])
def test_zarr_to_tiff_keeps_every_element(tmp_path, dtype, options, planes):
    """The TIFF's pages are the array's planes, byte for byte, in the byte order the store holds them
    in: Zarr v2 and v3, sharded or not, uncompressed, zlib and Zstandard, integers and floats of
    each size, chunks cut at the array's edges, and a chunk the store leaves out (all fill, which
    zarr-python does not write), of a fill value of 0 or another."""
    array = (_PLANE if not planes else np.stack([_PLANE + z for z in range(planes)])).astype(dtype)
    rows, columns = options["chunks"]
    array[..., :rows, :columns] = options.get("fill_value", 0)  # the first chunk of each plane: all fill
    if planes:
        options = {**options, "chunks": (1, rows, columns)}
        if "shards" in options:
            options["shards"] = (1, *options["shards"])
    got, order, left_out = _zarr_tiff(tmp_path / "a.zarr", array, **options)
    assert left_out == max(planes, 1)
    assert got.dtype.newbyteorder("=") == array.dtype.newbyteorder("=")
    assert got.astype(array.dtype).tobytes() == array.tobytes()
    assert order == (">" if array.dtype.byteorder == ">" else "<")


def _refused(tmp_path, match, array, **options):
    with pytest.raises(ValueError, match=match):
        _zarr_tiff(tmp_path / "a.zarr", array, **options)


def test_zarr_to_tiff_rejects_blosc(tmp_path):
    _refused(tmp_path, r"chunks encoded with blosc, which a TIFF tile cannot hold", np.zeros((32, 32), "u1"),
             zarr_format=2, chunks=(16, 16), compressors=numcodecs.Blosc())


def test_zarr_to_tiff_rejects_a_filter(tmp_path):
    _refused(tmp_path, r"chunks encoded with zarr2:delta \| zlib", np.zeros((32, 32), "<u2"), zarr_format=2,
             chunks=(16, 16), filters=[numcodecs.Delta(dtype="<u2")], compressors=numcodecs.Zlib())


def test_zarr_to_tiff_rejects_inner_chunks_a_tile_cannot_hold(tmp_path):
    """A sharded array's units are its inner chunks, whose chain is the inner codecs."""
    _refused(tmp_path, r"/: chunks encoded with gzip, which a TIFF tile cannot hold", np.zeros((32, 32), "u1"),
             zarr_format=3, shards=(32, 32), chunks=(16, 16), compressors=GzipCodec())


def test_zarr_to_tiff_rejects_chunk_sides_that_are_not_multiples_of_16(tmp_path):
    _refused(tmp_path, r"chunks of 24 x 16; a TIFF tile's sides are multiples of 16", np.zeros((48, 32), "u1"),
             zarr_format=3, chunks=(24, 16))


def test_zarr_to_tiff_rejects_chunks_of_several_planes(tmp_path):
    _refused(tmp_path, r"chunks of 2 planes; a TIFF page is one", np.zeros((4, 32, 32), "u1"), zarr_format=3,
             chunks=(2, 16, 16))


def test_zarr_to_tiff_rejects_an_array_of_four_axes(tmp_path):
    _refused(tmp_path, r"an array of 4 axes", np.zeros((1, 1, 16, 16), "u1"), zarr_format=3, chunks=(1, 1, 16, 16))


def test_zarr_to_tiff_rejects_fortran_order(tmp_path):
    _refused(tmp_path, r"its chunks hold it in another order than its own", np.zeros((32, 32), "u1"), zarr_format=2,
             chunks=(16, 16), order="F")


def test_zarr_to_tiff_rejects_complex_elements(tmp_path):
    _refused(tmp_path, r"elements of type .*, not integers or floats", np.zeros((32, 32), "<c8"), zarr_format=3,
             chunks=(16, 16))


def test_zarr_to_tiff_rejects_a_missing_chunk_of_no_fill_value(tmp_path):
    """A Zarr v2 array of a null fill value, a chunk of which the store does not hold."""
    path = tmp_path / "a.zarr"
    z = zarr.create_array(path, shape=(32, 32), chunks=(16, 16), dtype="u1", zarr_format=2, fill_value=None)
    z[...] = 1
    (path / "0.0").unlink()
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="a chunk the store leaves out, and no fill value to read it as"):
        example["tiff"](str(path))


def test_zarr_to_tiff_rejects_chunks_in_more_objects_than_a_reader_reads(tmp_path):
    _refused(tmp_path, r"chunks in 1025 objects; .* at most 1024 reads", np.ones((16, 16 * 1025), "u1"),
             zarr_format=2, chunks=(16, 16), compressors=None)


def test_zarr_to_tiff_reads_a_shard_index_of_big_endian_offsets(tmp_path):
    """refkv reads a shard index in either byte order, so the example takes any index refkv reads."""
    path = tmp_path / "a.zarr"
    sharding = ShardingCodec(chunk_shape=(16, 16), index_codecs=[BytesCodec(endian="big"), Crc32cCodec()])
    array = np.arange(32 * 32, dtype="u1").reshape(32, 32)
    array[:16, :16] = 0  # all fill: the shard leaves the inner chunk out
    got, _, left_out = _zarr_tiff(path, array, chunks=(32, 32), zarr_format=3, serializer=sharding, compressors=None)
    assert left_out == 1
    assert got.tobytes() == array.tobytes()


def test_zarr_to_tiff_rejects_a_store_of_several_arrays_without_a_name(tmp_path):
    group = zarr.open_group(tmp_path / "g.zarr", mode="w", zarr_format=3)
    group.create_array("a", shape=(16, 16), dtype="u1", chunks=(16, 16))
    group.create_array("b", shape=(16, 16), dtype="u1", chunks=(16, 16))
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match=r"name one of the store's arrays: \['a', 'b'\]"):
        example["tiff"](str(tmp_path / "g.zarr"))


def test_zarr_to_tiff_rejects_shards_of_several_sizes(tmp_path):
    """A rectilinear grid of shards, whose inner chunks are of one size."""
    with zarr.config.set({"array.rectilinear_chunks": True}):
        z = zarr.create_array(tmp_path / "a.zarr", shape=(96, 32), shards=[[32, 48, 16], [32]], chunks=(16, 16),
                              dtype="u1", zarr_format=3, compressors=None)
    z[...] = 1
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="chunks of several sizes along an axis"):
        example["tiff"](str(tmp_path / "a.zarr"))


def test_zarr_to_tiff_rejects_a_zipped_store(tmp_path):
    z = zarr.create_array(tmp_path / "a.zarr", shape=(16, 16), chunks=(16, 16), dtype="u1", zarr_format=3)
    z[...] = 1
    with zipfile.ZipFile(tmp_path / "a.zip", "w") as zf:
        for f in sorted((tmp_path / "a.zarr").rglob("*")):
            if f.is_file():
                zf.write(f, f.relative_to(tmp_path / "a.zarr").as_posix())
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="this example reads a store of objects, not a zipped one"):
        example["tiff"](str(tmp_path / "a.zip"))


def test_zarr_to_tiff_rejects_a_file_a_reader_does_not_take_in_one_value(tmp_path):
    """Uncompressed chunks of 2 GiB in all, in 129 objects of 16 MiB that hold no bytes on disk."""
    store = tmp_path / "a.zarr"
    store.mkdir()
    document = {"zarr_format": 2, "shape": [4096, 4096 * 129], "chunks": [4096, 4096], "dtype": "|u1",
                "compressor": None, "fill_value": 0, "order": "C", "filters": None}
    (store / ".zarray").write_text(json.dumps(document))
    for j in range(129):
        with (store / f"0.{j}").open("wb") as f:
            f.truncate(4096 * 4096)
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="2,147,483,648 bytes, which a reader with the default policy"):
        example["tiff"](str(store))


def _zarr2_document(tmp_path, shape, chunks):
    """A Zarr v2 store of an array of `shape` and `chunks` of uint8, which holds no chunk."""
    store = tmp_path / "a.zarr"
    store.mkdir()
    document = {"zarr_format": 2, "shape": shape, "chunks": chunks, "dtype": "|u1", "compressor": None,
                "fill_value": 0, "order": "C", "filters": None}
    (store / ".zarray").write_text(json.dumps(document))
    return str(store)


def test_zarr_to_tiff_rejects_a_plane_of_2_to_the_32_columns(tmp_path):
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match=r"planes or chunks of 2\*\*32 rows or columns or more"):
        example["tiff"](_zarr2_document(tmp_path, [16, 2**32], [16, 2**20]))


def test_zarr_to_tiff_rejects_a_fill_tile_of_more_than_2_gib(tmp_path):
    """A chunk the store leaves out, compressed, whose tile of the fill value is 4 GiB: refused before the
    example builds it."""
    store = _zarr2_document(tmp_path, [2**16, 2**16], [2**16, 2**16])
    document = json.loads((tmp_path / "a.zarr" / ".zarray").read_text())
    (tmp_path / "a.zarr" / ".zarray").write_text(json.dumps({**document, "compressor": {"id": "zlib", "level": 1}}))
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="whose tile, decoded, would be more than 2,147,483,648 bytes"):
        example["tiff"](store)


@pytest.mark.parametrize(("shape", "chunks"), [
    ([16 * (2**14 + 1)] * 2, [16, 16]),  # one page of (2**14 + 1)**2 tiles: their offsets and byte counts
    ([2**24, 16, 16], [1, 16, 16]),  # 2**24 pages of a tile each: their IFDs of 150 bytes
], ids=["tiles", "pages"])
def test_zarr_to_tiff_rejects_ifds_a_reader_does_not_take(tmp_path, shape, chunks):
    """An array, none of whose chunks the store holds, whose TIFF's IFDs alone are more than 2 GiB: refused before
    the example builds them."""
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="tiles, whose IFDs alone are more than 2,147,483,648"):
        example["tiff"](_zarr2_document(tmp_path, shape, chunks))


def test_zarr_to_tiff_rejects_an_uncompressed_file_over_2_gib_with_its_fill_tile(tmp_path):
    """128 uncompressed chunks of 16 MiB, which hold no bytes on disk, are 2 GiB; the tile of the fill value
    for the 129th, which the store leaves out, would take the file past it."""
    store = _zarr2_document(tmp_path, [4096, 4096 * 129], [4096, 4096])
    for j in range(128):
        with (tmp_path / "a.zarr" / f"0.{j}").open("wb") as f:
            f.truncate(4096 * 4096)
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match="bytes with its tile for the chunks the store leaves out"):
        example["tiff"](store)


def test_zarr_to_tiff_rejects_shards_refkv_keeps_whole(tmp_path):
    """A shard shorter than its index, whose array's units refkv keeps its shards."""
    path = tmp_path / "a.zarr"
    z = zarr.create_array(path, shape=(32, 32), chunks=(16, 16), shards=(32, 32), dtype="u1", compressors=None)
    z[...] = 1
    with (path / "c" / "0" / "0").open("r+b") as f:
        f.truncate(5)
    example = runpy.run_path(str(DOCS / "examples" / "zarr_to_tiff.py"))
    with pytest.raises(ValueError, match=r"/: chunks encoded with zarr3:sharding_indexed, which a TIFF tile"):
        example["tiff"](str(path))
