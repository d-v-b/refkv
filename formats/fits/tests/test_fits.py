"""The FITS IR: the Rust parser and its schema, the projection (formats/fits/spec.md) against
astropy's reading of every synthetic file, the references to the file, and the inputs the profile
rejects. FITS has no frozen Python reference: astropy is the independent reader."""

import bz2
import gzip
import json
import warnings
from typing import cast

import numpy as np
import paths
import pytest
import zarr
from astropy.io import fits
from ir_helpers import zarrified as shared_zarrified
from numpy.lib.recfunctions import structured_to_unstructured
from outputs import built_in

from refkv._narrow import at, integer, mapping, ndarray, sequence
from refkv.ir.output import Output
from refkv.zarrify import Rejected

FILES = sorted(p for p in paths.of("fits").fixtures.iterdir()
               if p.name.endswith((".fits", ".fz", ".fits.gz", ".fits.bz2")))
# a nameless column is valid FITS, which astropy cannot open (test_table_fields reads it)
NOT_READ_BY_ASTROPY = {"fits_bintable_unnamed.fits"}
ACCEPTED = [p for p in FILES if "reject" not in p.name and p.name not in NOT_READ_BY_ASTROPY]
REJECTED = [p for p in FILES if "reject" in p.name]
# hand-built fixtures astropy cannot read (an absent tile; no ZTILEn cards): the fixture whose
# image theirs is, read by astropy, with the rows an absent tile leaves at 0
SAME_IMAGE = {"fits_comp_hand_absent_tile": ("fits_comp_hand_one_column", slice(3, 6)),
              "fits_comp_hand_no_ztile": ("fits_comp_hand_one_column", None)}
COMMENTARY = ("COMMENT", "HISTORY", "")
# binary tables whose rows stay bytes: why (formats/fits/spec.md §4
# <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#4-tables>)
NOT_STRUCT = {"fits_bintable_same_name": "names", "fits_bintable_short_form": "width"}


def decoded_bytes(path) -> bytes:
    """The file's bytes, or what a compressed file decodes to."""
    raw = path.read_bytes()
    return gzip.decompress(raw) if path.suffix == ".gz" else bz2.decompress(raw) if path.suffix == ".bz2" else raw


def zarrified(path, tmp_path) -> tuple[Output, zarr.Group]:
    """(the output, the hierarchy's root group); the IR covers the file, which the output references
    whole (ir_helpers.zarrified)."""
    out, root, _ = shared_zarrified(path, tmp_path, "fits")
    return out, root

def card_value(v):
    """astropy's card value as the convention writes it (formats/fits/spec.md §5.3
    <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#53-cards>)."""
    if isinstance(v, fits.card.Undefined):
        return None
    if isinstance(v, bool):
        return v
    if isinstance(v, int):
        return v
    if isinstance(v, complex):
        return [v.real, v.imag]
    return v


def same_cards(ours, theirs):
    """Our cards are astropy's: keyword, value and comment, card for card (a commentary card's
    text is its comment here and its value in astropy; a joined long string's comments are
    compared loosely, since astropy joins them its own way)."""
    assert len(ours) == len(theirs), (len(ours), len(theirs))
    for (keyword, value, comment), card in zip(ours, theirs, strict=True):
        assert keyword == card.keyword, (keyword, card.keyword)
        if card.keyword in COMMENTARY:
            assert value is None, (comment, card.value)
            assert comment == card.value.rstrip(), (comment, card.value)
            continue
        want = card_value(card.value)
        if isinstance(want, float) and isinstance(value, (int, float)):
            assert float(value) == want, (keyword, value, want)
        else:
            assert value == want, (keyword, value, want)
        if not (isinstance(want, str) and len(want) > 60):
            assert (comment or "") == card.comment, (keyword, comment, card.comment)


def same_pixels(ours, theirs, what, table=None):
    """Integers equal, and unquantized floats; quantized floats equal within the rounding of
    `(I - R + 0.5) * scale + zero`, NaNs in the same places: the convention computes it in
    binary64 with each operation rounded (spec/zarrify.md §1.3
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#13-arithmetic>), while astropy's
    build may fuse the multiply and the add; the two differ by a few units in the last place of
    the intermediate `I * scale`, which SUBTRACTIVE_DITHER_2 (integers near -2^31, a zero of
    the same size) makes about 1e-6 absolute after the cancellation, and the cast to the
    array's type can then move its last bit (one ulp of the value, relative)."""
    if theirs.dtype.kind != "f" or table is None or "ZSCALE" not in table.dtype.names:
        assert np.array_equal(ours, theirs, equal_nan=theirs.dtype.kind == "f"), what
        return
    bound = 8 * np.finfo(np.float64).eps * (np.max(np.abs(table["ZZERO"])) + 2.0**31 * np.max(np.abs(table["ZSCALE"])))
    assert np.allclose(ours, theirs, rtol=np.finfo(theirs.dtype).eps, atol=bound, equal_nan=True), what


@pytest.mark.parametrize("path", ACCEPTED, ids=lambda p: p.name)
def test_matches_astropy(path, tmp_path):
    """Every HDU is a node of its index: an image's array is astropy's data (stored values),
    a table's rows and heap are the file's bytes, every node's cards are astropy's, the root
    lists the HDUs with their offsets, and the output references the file whole."""
    out, root = zarrified(path, tmp_path)
    raw = decoded_bytes(path)
    meta = mapping(at(root.attrs, "refkv_zarrified", "fits"))
    same = SAME_IMAGE.get(path.stem)
    with (warnings.catch_warnings(),
          fits.open(path, do_not_scale_image_data=True, disable_image_compression=True) as hdul,
          fits.open(path, do_not_scale_image_data=True) as decoded):
        warnings.simplefilter("ignore")  # astropy's warnings about the odd fixtures (truncated, trailing bytes)
        assert len(sequence(meta["hdus"])) == len(hdul)
        # astropy is unannotated: pyrefly takes an index of an HDUList for a slice of it
        primary = cast("fits.PrimaryHDU", hdul[0])
        if meta["cards"] is None:
            assert len(primary.header) > 700  # past the cards budget
        else:
            same_cards(meta["cards"], primary.header.cards)
        for i, hdu in enumerate(hdul):
            entry = mapping(at(meta, "hdus", i))
            info = hdu.fileinfo()
            assert entry["index"] == i
            assert entry["offset"] == info["hdrLoc"]
            assert entry["data_offset"] == info["datLoc"]
            assert entry["name"] == (hdu.name if hdu.name and hdu.name != "PRIMARY" else None) or (
                i == 0 and entry["name"] is None)
            node = root[str(i)]
            own = mapping(at(node.attrs, "refkv_zarrified", "fits"))
            assert own["index"] == i
            if own["cards"] is not None:
                same_cards(own["cards"], hdu.header.cards)
            else:
                assert len(hdu.header) > 700
            if hdu.header.get("ZIMAGE"):
                # a tile-compressed image: the table's cards above, astropy's decoded pixels here
                assert entry["kind"] == "image"
                assert at(entry, "compression", "type") == hdu.header["ZCMPTYPE"].replace("RICE_ONE", "RICE_1")
                if same is not None:
                    ref, absent = same
                    with fits.open(paths.of("fits").fixtures / f"{ref}.fits", do_not_scale_image_data=True) as other:
                        # astropy is unannotated (as above)
                        want = cast("fits.CompImageHDU", other[1]).data.copy()
                    if absent is not None:
                        want[absent] = 0
                else:
                    want = cast("fits.CompImageHDU", decoded[i]).data  # astropy is unannotated (as above)
                image = root.get_array(str(i))
                assert image.shape == want.shape
                assert image.dtype == want.dtype.newbyteorder("=")
                same_pixels(image[...], want, path.stem, hdu.data if same is None else None)
                codec = mapping(at(json.loads(out.bytes_entries[f"{i}/zarr.json"]), "codecs", 0))
                assert codec["name"] == "refkv.fits_tiles"
                assert at(codec, "configuration", "compression") == at(entry, "compression", "type")
                continue
            if isinstance(hdu, (fits.BinTableHDU, fits.TableHDU)):
                assert entry["kind"] == "table"
                n1, n2 = hdu.header["NAXIS1"], hdu.header["NAXIS2"]
                forms = [hdu.header[f"TFORM{k}"] for k in range(1, hdu.header["TFIELDS"] + 1)]
                assert [mapping(c)["form"] for c in sequence(own["columns"])] == forms
                table = root.get_group(str(i))
                rows = table.get_array("rows")
                stored = raw[info["datLoc"]:info["datLoc"] + n1 * n2]
                if own["not_struct"] is None:
                    assert rows.shape == (n2,)
                    same_rows(ndarray(rows[...]), stored, sequence(own["columns"]), hdu)
                else:
                    assert own["not_struct"] == NOT_STRUCT.get(path.stem, "ascii")
                    assert rows.shape == (n2, n1)
                    assert not n1 * n2 or ndarray(rows[...]).tobytes() == stored
                theap = hdu.header.get("THEAP", n1 * n2)
                heap = hdu.header["PCOUNT"] - (theap - n1 * n2)
                if heap:
                    stored = ndarray(table.get_array("heap")[...])
                    assert stored.tobytes() == raw[info["datLoc"] + theap:info["datLoc"] + theap + heap]
                else:
                    assert "heap" not in table
            elif hdu.header["NAXIS"] == 0:
                assert entry["kind"] == "empty"
                assert isinstance(node, zarr.Group)
                assert list(node) == []
            else:
                assert entry["kind"] == "image"
                want = hdu.data
                image = root.get_array(str(i))
                assert image.shape == tuple(hdu.header[f"NAXIS{k}"] for k in range(hdu.header["NAXIS"], 0, -1))
                assert image.dtype == want.dtype.newbyteorder("=")
                assert at(image.attrs, "refkv_zarrified", "fits", "bzero") == hdu.header.get("BZERO")
                if want.size:
                    assert np.array_equal(ndarray(image[...]), want, equal_nan=want.dtype.kind == "f")


def same_rows(rows: np.ndarray, stored: bytes, columns, hdu) -> None:
    """A table's `struct` rows are the file's bytes, big-endian, and each field holds its column's
    stored values as astropy reads them (formats/fits/spec.md §4
    <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#4-tables>): an unscaled value,
    a logical's byte, a string's bytes, a descriptor's pair."""
    assert rows.astype(rows.dtype.newbyteorder(">")).tobytes() == stored
    if not len(rows):
        return
    theirs = np.asarray(hdu.data)
    for k, column in enumerate(columns):
        field = mapping(column)["field"]
        if field is None:
            assert theirs.dtype[k].itemsize == 0
            continue
        ours = rows[str(field)]
        if ours.dtype.names:
            ours = structured_to_unstructured(ours)
        values = theirs[theirs.dtype.names[k]]
        assert np.array_equal(ours.reshape(len(rows), -1), values.reshape(len(rows), -1)), field


# fixture: (chunk shape of the array at `path`, the number of its chunks, the parts of one chunk key)
CHUNKS = {
    "fits_chunk_planes": ("0", [10, 128, 256], 2, ("0/c/1/0/0", 1)),
    "fits_chunk_rows": ("0", [550, 1000], 2, ("0/c/1/0", 1)),
    "fits_chunk_edge_literal": ("0", [1, (1 << 19) + 1], 2, ("0/c/0/1", 2)),
    "fits_primary_uint16": ("0", [6, 8], 1, ("0/c/0/0", 1)),
    "fits_bintable_heap": ("1/rows", [3], 1, ("1/rows/c/0", 1)),
    "fits_bintable_same_name": ("1/rows", [2, 14], 1, ("1/rows/c/0/0", 1)),
    # tile-compressed: 1100 row tiles of 2000 bytes, 367 per chunk; 3 x 4 tiles of 100 x 100 in one
    # chunk; a chunk's reference is its prefix (a literal) and one range per run of adjacent tiles
    "fits_comp_chunk_rows": ("1", [367, 1000], 3, ("1/c/1/0", 2)),
    "fits_comp_tiles_square": ("1", [300, 350], 1, ("1/c/0/0", 2)),
    "fits_comp_hand_heap_gaps": ("1", [12, 20], 1, ("1/c/0/0", 5)),
}


@pytest.mark.parametrize("name", sorted(CHUNKS))
def test_chunks(name, tmp_path):
    """Images and table rows are cut as contiguous values with the 2^20 limit (conventions §7
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays>);
    an edge chunk is one range and its padding, a range of the zero data source."""
    path, shape, count, (key, parts) = CHUNKS[name]
    out, root = zarrified(paths.of("fits").fixtures / f"{name}.fits", tmp_path)
    assert list(root.get_array(path).chunks) == shape
    assert sum(1 for k in out.refs if k.startswith(f"{path}/c/")) == count
    assert len(out.refs[key]) == parts


@pytest.mark.parametrize(("name", "method", "codec"), [
    ("fits_gzip_mef.fits.gz", "gzip", "gzip"),
    ("fits_gzip_members.fits.gz", "gzip", "gzip"),
    ("fits_bzip2_mef.fits.bz2", "bzip2", "numcodecs.bz2"),
    ("fits_bzip2_streams.fits.bz2", "bzip2", "numcodecs.bz2"),
])
def test_compressed_arrays_are_the_whole_file(name, method, codec, tmp_path):
    """Each array of a compressed file is one chunk, the whole file, whose codecs keep the array's
    bytes of what it decodes to (formats/fits/spec.md §2.1
    <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#21-a-compressed-file>), and the
    arrays and their metadata are those of the same file not compressed, but for the chunks."""
    path = paths.of("fits").fixtures / name
    out, root = zarrified(path, tmp_path)
    plain, plain_root = zarrified(paths.of("fits").fixtures / "fits_mef_sci_err_dq.fits", tmp_path)
    decoded = decoded_bytes(path)
    assert at(root.attrs, "refkv_zarrified", "fits", "stream") == {"method": method, "size": len(decoded)}
    assert at(plain_root.attrs, "refkv_zarrified", "fits", "stream") is None
    assert at(root.attrs, "refkv_zarrified", "fits", "hdus") == at(plain_root.attrs, "refkv_zarrified", "fits", "hdus")
    size = path.stat().st_size
    for i in range(1, 7):
        doc = mapping(json.loads(out.bytes_entries[f"{i}/zarr.json"]))
        entry = mapping(at(root.attrs, "refkv_zarrified", "fits", "hdus", i))
        assert sequence(doc["codecs"])[1:] == [
            {"name": "refkv.skip", "configuration": {"length": entry["data_offset"], "keep": entry["data_bytes"]}},
            {"name": codec, "configuration": {"level": 1}},
        ]
        assert sum(1 for k in out.refs if k.startswith(f"{i}/c/")) == 1
        assert len(out.refs[f"{i}/c/0/0"]) == 1
        assert out.refs[f"{i}/c/0/0"][0][-1] == size
        same = root.get_array(str(i))
        assert same.chunks == same.shape
        assert np.array_equal(ndarray(same[...]), ndarray(plain_root.get_array(str(i))[...]))
    assert plain.summary["stream"] is None
    assert out.summary["stream"] == method


def test_deflate_as_writers_compress(tmp_path):
    """A file gzip's deflate compressed, which the fixtures' stored blocks are not: a table's rows
    and its heap read as in the file."""
    plain = (paths.of("fits").fixtures / "fits_bintable_heap.fits").read_bytes()
    path = tmp_path / "deflated.fits.gz"
    path.write_bytes(gzip.compress(plain))
    _, root = zarrified(path, tmp_path)
    _, want = zarrified(paths.of("fits").fixtures / "fits_bintable_heap.fits", tmp_path)
    for name in ("1/rows", "1/heap"):
        assert np.array_equal(ndarray(root.get_array(name)[...]), ndarray(want.get_array(name)[...]))


def test_compressed_array_without_data_has_no_chunk(tmp_path):
    """An array of a size 0 has no chunk in a compressed file either."""
    out, root = zarrified(paths.of("fits").fixtures / "fits_gzip_no_data.fits.gz", tmp_path)
    for name, array in root.members(max_depth=None):
        if isinstance(array, zarr.Array) and 0 in array.shape:
            assert not [k for k in out.refs if k.startswith(f"{name}/c/")]


def test_table_fields(tmp_path):
    """A column's `field` names its field, `col<n>` for a column with no name; a column of repeat 0
    has none; the rows' `not_struct` is null, or why they stay bytes (formats/fits/spec.md §4
    <https://github.com/d-v-b/refkv/blob/main/formats/fits/spec.md#4-tables>)."""
    def own(name: str) -> dict:
        _, root = zarrified(paths.of("fits").fixtures / f"{name}.fits", tmp_path)
        return dict(mapping(at(root["1"].attrs, "refkv_zarrified", "fits")))

    unnamed = own("fits_bintable_unnamed")
    assert [mapping(c)["field"] for c in sequence(unnamed["columns"])] == ["a", "col2", "c", None]
    assert unnamed["not_struct"] is None
    _, root = zarrified(paths.of("fits").fixtures / "fits_bintable_unnamed.fits", tmp_path)
    rows = ndarray(root.get_array("1/rows")[...])
    assert rows["a"].tolist() == [1, 2]
    assert rows["col2"].tolist() == [(1.5, 2.5), (3.5, 4.5)]
    assert rows["c"].tolist() == [3, 4]
    assert own("fits_bintable_same_name")["not_struct"] == "names"
    assert own("fits_bintable_short_form")["not_struct"] == "width"
    assert own("fits_asciitable")["not_struct"] == "ascii"
    # a descriptor column's field is its pair: the values stay in the heap
    _, root = zarrified(paths.of("fits").fixtures / "fits_bintable_heap.fits", tmp_path)
    rows = ndarray(root.get_array("1/rows")[...])
    assert rows["var"].tolist() == [(3, 0), (0, 6), (1, 6)]
    assert rows["xyz"].tolist() == [(1, 2), (3, 4), (5, 6)]


def test_summary(tmp_path):
    out, _ = zarrified(paths.of("fits").fixtures / "fits_mef_sci_err_dq.fits", tmp_path)
    s = out.summary
    assert s["hdus"] == 7
    assert s["kinds"] == {"empty": 1, "image": 6}
    assert s["tables"] == 0
    # one window holds the file, past the first 552 bytes that choosing its profile read (spec/zarrify.md §1.2
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), which the run reads again
    size = (paths.of("fits").fixtures / "fits_mef_sci_err_dq.fits").stat().st_size
    assert integer(at(s, "planner", "bytes")) <= 552 + size


@pytest.mark.parametrize("path", REJECTED, ids=lambda p: p.name)
def test_rejected(path):
    with pytest.raises(Rejected):
        built_in(str(path))
