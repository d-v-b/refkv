"""The documentation's examples: each one a file that runs, quoted verbatim by its page."""

import io
import json
import re
import runpy
import struct
from typing import Any

import numpy as np
import paths
import pytest
import tifffile
import zarr

import refkv
import refkv.zarr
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
