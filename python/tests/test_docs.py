"""The documentation's examples: each one a file that runs, quoted verbatim by its page."""

import io
import re
import runpy
import struct
import zlib
from typing import Any

import numpy as np
import paths
import pytest
import tifffile
import zarr

import refkv
import refkv.zarr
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
    """examples/manifest_audit.py's functions, where DuckDB and polars are installed (not on
    free-threaded CPython, for which neither has wheels)."""
    pytest.importorskip("duckdb")
    pytest.importorskip("polars")
    return runpy.run_path(str(DOCS / "examples" / "manifest_audit.py"))


def test_manifest_audit_example_runs(manifest_audit, tmp_path, monkeypatch, capsys):
    """examples/manifest_audit.py writes its three inputs, audits them, and reads every chunk."""
    monkeypatch.chdir(tmp_path)
    monkeypatch.setattr("sys.argv", ["manifest_audit.py"])
    runpy.run_path(str(DOCS / "examples" / "manifest_audit.py"), run_name="__main__")
    assert "7 chunks read as the manifest says, 0 not decoding to their chunk's size" in capsys.readouterr().out


def test_manifest_audit_reads_every_chunk(manifest_audit, tmp_path):
    """The audit of each input the example writes: its chunks, each read and decoded to its size,
    and its fetches, with their object's URL: the .npy file's one range, the .npz archive's two
    deflated streams, and one range of each of the Zarr store's four chunk objects."""
    npy, npz, store = manifest_audit["write_inputs"](tmp_path / "in")
    found = {}
    for path in (npy, npz, store):
        chunks, reads, wrong = manifest_audit["audit"](path)
        assert wrong == []
        assert set(chunks.column("file").to_pylist()) == set(reads.get_column("file").to_list()) == {str(path)}
        found[path.name] = (chunks.num_rows, sorted(reads.select("object", "url", "length").rows(), key=str))
    assert found["image.npy"] == (1, [(None, path_reference(str(npy)), 80_000)])
    assert found["pair.npz"][0] == 2
    assert [(key, url) for key, url, _ in found["pair.npz"][1]] == [(None, path_reference(str(npz)))] * 2
    assert found["tiles.zarr"][0] == 4
    keys = ["t/0.0", "t/0.1", "t/1.0", "t/1.1"]
    assert [key for key, _, _ in found["tiles.zarr"][1]] == keys
    assert all(url.startswith("file:") and url.endswith(key) for key, url, _ in found["tiles.zarr"][1])


def test_manifest_audit_lists_a_chunk_that_does_not_decode(manifest_audit, tmp_path):
    store = manifest_audit["write_inputs"](tmp_path / "in")[2]
    (store / "t" / "0.1").write_bytes(b"not zlib")
    [wrong] = manifest_audit["audit"](store)[2]
    assert wrong.startswith(f"{store} t/.zarray chunk [0, 1] does not decode: ")


def test_manifest_audit_lists_a_chunk_of_another_size(manifest_audit, tmp_path):
    store = manifest_audit["write_inputs"](tmp_path / "in")[2]
    (store / "t" / "1.1").write_bytes(zlib.compress(bytes(10)))
    assert manifest_audit["audit"](store)[2] == [f"{store} t/.zarray chunk [1, 1] decodes to 10 bytes, not 8192"]


def _pages(files):
    """Every page of the TIFF files `files`, in order, as arrays."""
    pages = []
    for path in files:
        with tifffile.TiffFile(path) as tf:
            pages += [page.asarray() for page in tf.pages]
    return pages


@pytest.mark.parametrize("byteorder", ["<", ">"])
def test_tiff_concat_keeps_every_page(tmp_path, byteorder):
    """The stack's pages are the inputs' pages, in order, whatever their coding: strips of
    several rows, tiles, zlib, a predictor, RGB, floats, several pages in one file (written
    together, so their strips are contiguous, or appended, so they are not), and tags whose
    values are not inline."""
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
    expected = _pages(files)
    assert len(got) == len(expected) == 10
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
