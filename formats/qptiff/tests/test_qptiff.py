"""QPTIFF on the IR (formats/qptiff/spec.md): the Rust TIFF parser with QPTIFF's refinement and the
QPTIFF projection on the synthetic fixtures: every accepted file is a valid IR that covers its
source, its levels read through zarr equal what tifffile decodes, its layout (channels, levels in
tiles and strips, omero, scale and position) is the convention's, and each input the profile
rejects is rejected for the convention's reason. QPTIFF has no frozen reference twin: tifffile is
the independent reader."""

import json
import logging
import re
import struct
from typing import cast

import imagecodecs
import numpy as np
import paths
import pytest
import tifffile
import zarr
from ir_helpers import assert_references_the_file, omero_and_expected_windows
from outputs import built_in, ir_of

from refkv._narrow import at, mapping, ndarray, sequence
from refkv.errors import BudgetExceeded
from refkv.zarr import ZarrStore
from refkv.zarrify import Rejected, zarrify

logging.getLogger("tifffile").setLevel(logging.ERROR)  # its warnings on the rejected fixtures

QPTIFFS = sorted(paths.of("qptiff").fixtures.glob("qptiff_*.qptiff"))
REJECTED = {
    "channel_count": "a QPTIFF with 3 channels has 2 ReducedResolution images, not a multiple of 3",
    "late_full": "a QPTIFF FullResolution image follows the baseline images",
    "level_grows": "QPTIFF level 1 is not smaller than level 0",
    "level_mismatch": "the images of QPTIFF level 1 differ in size, tiling or format",
    "no_description": "IFD 0 of a QPTIFF has no PerkinElmer-QPI image description",
    "not_baseline": "IFD 0 of a QPTIFF is not a FullResolution image",
    "rgb_channels": "QPTIFF channels have 3 samples per pixel",
    "strip_count": "IFD at 8 has 3 tiles or strips, expected 5",
}


def docs(out) -> dict:
    return {k: json.loads(v) for k, v in out.bytes_entries.items()
            if k.endswith("zarr.json") and not k.startswith("refkv_source/")}


def tifffile_levels(path) -> list[np.ndarray]:
    """Each level's pixels as tifffile decodes the pages, grouped by the ImageType of their
    descriptions (the convention §3
    <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#3-images-and-channels>), as
    `[c, y, x]` arrays: the channels stacked, or an RGB image's samples first. A level in
    strips whose last strip is short and whose compression is neither none nor LZW is not a
    level (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#42-tiles-and-strips>)."""
    with tifffile.TiffFile(path) as tf:
        pages = [p for p in tf.pages if isinstance(p, tifffile.TiffPage)]
        assert len(pages) == len(tf.pages)  # pages, not frames (tifffile's default)
        kinds = [(re.search(r"<ImageType>([^<]*)</ImageType>", p.description or "") or [None, None])[1]
                 for p in pages]
        full = [i for i, k in enumerate(kinds) if k == "FullResolution"]
        reduced = [i for i, k in enumerate(kinds) if k == "ReducedResolution"]
        n = len(full)
        out = []
        for ks in [full] + [reduced[i:i + n] for i in range(0, len(reduced), n)]:
            page = pages[ks[0]]
            if not page.is_tiled and page.compression not in (1, 5):
                rows = min(page.tags[278].value if 278 in page.tags else page.imagelength, page.imagelength)
                if page.imagelength > rows and page.imagelength % rows:
                    continue
            a = np.stack([tf.pages[k].asarray() for k in ks])
            # an RGB image's samples first; one gray channel has no channel axis
            out.append(np.moveaxis(a[0], -1, 0) if a.ndim == 4 else a[0] if n == 1 else a)
        return out


@pytest.mark.parametrize("path", QPTIFFS, ids=lambda p: p.name)
def test_accepted_fixtures_are_valid_irs_that_cover_the_file(path, tmp_path):
    data = path.read_bytes()
    fmt, out = built_in(str(path), f"https://data.test/{path.name}")
    ir = ir_of(out)
    assert fmt == "qptiff"
    ir.check()
    root = docs(out)["zarr.json"]["attributes"]["refkv_zarrified"]
    assert root["profile"] == "qptiff"
    assert root["qptiff"] == {"byte_order": "little", "bigtiff": "bigtiff" in path.name}
    assert_references_the_file(out, data, tmp_path)


@pytest.mark.parametrize("path", QPTIFFS, ids=lambda p: p.name)
def test_levels_read_as_tifffile_decodes_them(path):
    """Every level, read through zarr-python (the LZW codec, JPEG strips, the rectilinear grid
    of a short last strip), equals the channels' pages as tifffile decodes them."""
    zarr.config.set({"array.rectilinear_chunks": True})
    store = zarrify(str(path))
    assert store.info["format"] == "qptiff"
    g = zarr.open_group(ZarrStore(store), mode="r", zarr_format=3)
    want = tifffile_levels(path)
    assert [at(d, "path") for d in sequence(at(g.attrs, "ome", "multiscales", 0, "datasets"))] == [
        str(i) for i in range(len(want))]
    for i, level in enumerate(want):
        got = ndarray(g.get_array(str(i))[...])
        assert got.dtype == level.dtype, (path.name, i)
        assert got.shape == level.shape, (path.name, i)
        assert np.array_equal(got, level), (path.name, i)


def test_layout_of_the_fluorescence_scan():
    """The convention §3 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#3-images-and-channels>
    and §4 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#4-the-image> on
    qptiff_fl_uint8_lzw.qptiff: three LZW channels with names (an entity decoded, a ScanProfile's
    Name not taken) and colors in omero, the pixel size from the resolution tags, the position
    from XPosition and YPosition, two tiled levels and one in strips of 16 rows whose last strip
    is 8 rows, padded to the chunk with a literal tail spliced into its LZW stream; the
    thumbnail, overview and label are not levels."""
    _, out = built_in(str(paths.of("qptiff").fixtures / "qptiff_fl_uint8_lzw.qptiff"), "u")
    d = docs(out)
    ome = d["zarr.json"]["attributes"]["ome"]
    ms = ome["multiscales"][0]
    assert ms["name"] == "Fixture-Slide"
    assert [a["name"] for a in ms["axes"]] == ["c", "y", "x"]
    assert [a.get("unit") for a in ms["axes"]] == [None, "micrometer", "micrometer"]
    scales = [ds["coordinateTransformations"][0]["scale"] for ds in ms["datasets"]]
    assert scales[0] == [1, 10000 / 20080, 10000 / 20080]
    assert scales[1][1] == 2 * scales[0][1]
    assert all(ds["coordinateTransformations"][1] == {"type": "translation", "translation": [0, 484400.0, 88600.0]}
               for ds in ms["datasets"])
    assert [{k: v for k, v in c.items() if k != "window"} for c in ome["omero"]["channels"]] == [
        {"label": "DAPI", "color": "0000FF", "active": True},
        {"label": "Cy3 & TRITC", "color": "FF3C9D", "active": True},
        {"label": "Opal 520", "color": "00FF00", "active": True},
    ]  # their windows sampled (test_omero_windows_sample_the_coarsest_level)
    assert d["0/zarr.json"]["shape"] == [3, 96, 128]
    assert d["0/zarr.json"]["chunk_grid"] == {"name": "regular", "configuration": {"chunk_shape": [1, 32, 32]}}
    assert d["0/zarr.json"]["codecs"] == [{"name": "bytes"}, {"name": "refkv.tiff_lzw"}]
    assert d["2/zarr.json"]["shape"] == [3, 24, 32]
    assert d["2/zarr.json"]["chunk_grid"] == {"name": "regular", "configuration": {"chunk_shape": [1, 16, 32]}}
    chunks = sorted(k for k in out.refs if not k.startswith("refkv_source/"))
    assert len(chunks) == 3 * (12 + 4 + 2)
    assert chunks[-1] == "2/c/2/1/0"
    assert len(out.refs["0/c/1/2/3"]) == 1
    assert len(out.refs["0/c/1/2/3"][0]) == 2  # one range of source 0
    first, second = out.refs["2/c/0/0/0"], out.refs["2/c/0/1/0"]
    assert len(first) == 1
    assert len(second) == 2
    assert isinstance(second[1], bytes)  # the strip's prefix, then the tail
    a, b = first[0], second[0]
    assert isinstance(a, tuple)  # ranges of source 0
    assert len(a) == 2
    assert isinstance(b, tuple)
    assert len(b) == 2
    assert b[0] == a[0] + a[1]  # the last strip follows the first
    assert len(out.data) == 0  # no JPEG, no zeros: no data sources


def test_layout_of_an_rgb_scan_and_of_component_data():
    """An RGB brightfield scan is one channel of 3 interleaved samples (transpose, chunk c of 3,
    omero per sample with a shared JPEG prefix), and its JPEG level in strips whose last strip
    is short is not a level; a short last strip of an uncompressed level is padded with a zero
    data source; inForm's float32 component data in LZW strips has no pyramid."""
    _, out = built_in(str(paths.of("qptiff").fixtures / "qptiff_bf_rgb_jpeg.qptiff"), "u")
    d = docs(out)
    assert d["0/zarr.json"]["codecs"] == [{"name": "transpose", "configuration": {"order": [1, 2, 0]}},
                                          {"name": "imagecodecs_jpeg"}]
    assert d["0/zarr.json"]["chunk_grid"]["configuration"]["chunk_shape"] == [3, 32, 32]
    labels = [c["label"] for c in d["zarr.json"]["attributes"]["ome"]["omero"]["channels"]]
    assert labels == ["BrightField R", "BrightField G", "BrightField B"]
    assert len(out.data) == 1
    assert out.data
    assert len(out.refs["0/c/0/0/0"]) == 3  # SOI, the Adobe marker, the rest
    assert "2/zarr.json" not in d
    assert not any(k.startswith("2/") for k in out.refs)  # 24 rows in JPEG strips of 16
    assert out.summary["levels"] == [[3, 96, 128], [3, 48, 64]]

    _, out = built_in(str(paths.of("qptiff").fixtures / "qptiff_bf_rgb_uncompressed.qptiff"), "u")
    d = docs(out)
    assert d["1/zarr.json"]["chunk_grid"] == {"name": "regular", "configuration": {"chunk_shape": [3, 24, 32]}}
    assert sorted(k for k in out.refs if k.startswith("1/")) == ["1/c/0/0/0", "1/c/0/1/0"]
    whole, last = out.refs["1/c/0/0/0"], out.refs["1/c/0/1/0"]
    assert len(whole) == 1
    assert len(last) == 2
    assert last[0][1] == 8 * 32 * 3
    assert last[1] == (1, 0, 16 * 32 * 3)
    assert list(out.data) == [bytes(16 * 32 * 3)]  # the zeros, one data source

    _, out = built_in(str(paths.of("qptiff").fixtures / "qptiff_component_float32_strips.qptiff"), "u")
    d = docs(out)
    assert d["0/zarr.json"]["data_type"] == "float32"
    assert "1/zarr.json" not in d
    assert d["0/zarr.json"]["chunk_grid"] == {"name": "regular", "configuration": {"chunk_shape": [1, 16, 48]}}
    assert len(out.refs["0/c/1/2/0"]) == 2
    assert isinstance(out.refs["0/c/1/2/0"][1], bytes)
    assert d["zarr.json"]["attributes"]["ome"]["multiscales"][0]["name"] == "HnE_3"
    channels = d["zarr.json"]["attributes"]["ome"]["omero"]["channels"]
    assert [{k: v for k, v in c.items() if k != "window"} for c in channels] == [
        {"label": "Eosin", "color": "FF3C9D", "active": True},
        {"label": "Hematoxylin", "color": "32459D", "active": True}]


@pytest.mark.parametrize("path", QPTIFFS, ids=lambda p: p.name)
def test_omero_windows_sample_the_coarsest_level(path):
    """§4.3 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#43-arrays>: each
    channel's window is the one numpy computes from the coarsest level read through zarr-python
    (ir_helpers.omero_and_expected_windows), and a float channel without one has none."""
    omero, want = omero_and_expected_windows(path, "qptiff")
    assert [mapping(c).get("window") for c in sequence(at(omero, "channels"))] == want


def test_windows_of_rgb_samples_are_the_type_range():
    """The uncompressed RGB scan's samples, which the core decodes, keep the type's range: a
    window per sample would tint them."""
    _, out = built_in(str(paths.of("qptiff").fixtures / "qptiff_bf_rgb_uncompressed.qptiff"), "u")
    full = {"min": 0, "max": 255, "start": 0, "end": 255}
    assert [c["window"] for c in docs(out)["zarr.json"]["attributes"]["ome"]["omero"]["channels"]] == [full] * 3


def test_tiles_listed_in_the_strips_tables_are_the_same_levels(tmp_path):
    """§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#42-tiles-and-strips>:
    an IFD with TileWidth and TileLength is tiled, and its tiles are those of StripOffsets and
    StripByteCounts where it has neither TileOffsets nor TileByteCounts, as in the TIFF convention:
    the fluorescence scan whose every tiled IFD has its tables renamed to the strips' has the
    documents and the references of the scan, and tifffile reads the same pixels of it."""
    name = "qptiff_fl_uint8_lzw.qptiff"
    b = bytearray((paths.of("qptiff").fixtures / name).read_bytes())
    renamed = 0
    with tifffile.TiffFile(paths.of("qptiff").fixtures / name) as tf:
        for page in tf.pages:
            assert isinstance(page, tifffile.TiffPage)
            if page.is_tiled:
                for tiles, strips in ((324, 273), (325, 279)):
                    struct.pack_into(f"{tf.byteorder}H", b, page.tags[tiles].offset, strips)
                renamed += 1
    assert renamed == 6  # the three channels' IFDs of the two tiled levels
    (tmp_path / name).write_bytes(b)
    original = paths.of("qptiff").fixtures / name
    for want, got in zip(tifffile_levels(original), tifffile_levels(tmp_path / name), strict=True):
        assert np.array_equal(want, got)
    (_, want), (_, got) = (built_in(str(p / name), "https://data.test/scan.qptiff")
                                 for p in (paths.of("qptiff").fixtures, tmp_path))
    assert docs(got) == docs(want)
    assert got.refs == want.refs
    assert len(got.refs) > 6


def broken(tmp_path, name: str, key: str):
    """A copy of the fixture `name` whose chunk `key` (one range of the source, not a padded
    last strip) is overwritten with 0xFF bytes, which no LZW stream starts with: the IR
    output of the copy."""
    path = paths.of("qptiff").fixtures / name
    _, out = built_in(str(path), "u")
    part, = out.refs[key]
    assert isinstance(part, tuple)
    assert len(part) == 2
    offset, length = part
    b = bytearray(path.read_bytes())
    b[offset:offset + length] = b"\xff" * length
    (tmp_path / name).write_bytes(b)
    _, out = built_in(str(tmp_path / name), "u")
    return [c.get("window") for c in docs(out)["zarr.json"]["attributes"]["ome"]["omero"]["channels"]]


def test_a_chunk_that_does_not_decode_gives_the_type_range(tmp_path):
    """Channel 1's sampled strip of the coarsest level (level 2, 24 rows in strips of 16: strip 0)
    not decoding gives that channel uint8's range; the others are sampled."""
    windows = broken(tmp_path, "qptiff_fl_uint8_lzw.qptiff", "2/c/1/0/0")
    assert windows[1] == {"min": 0, "max": 255, "start": 0, "end": 255}
    assert windows[0]["start"] > 0
    assert windows[2]["start"] > 0


def test_a_float_chunk_that_does_not_decode_gives_no_window(tmp_path):
    """Channel 0's sampled strip of the float32 component data (40 rows in strips of 16: strip 1)
    not decoding leaves that channel without a window, which a float type has no range for."""
    windows = broken(tmp_path, "qptiff_component_float32_strips.qptiff", "0/c/0/1/0")
    assert windows[0] is None
    assert windows[1] is not None


def test_unknown_and_undescribed_images_are_ignored_and_96_dpi_is_no_pixel_size():
    """qptiff_fl_uint16_lzw_bigtiff.qptiff: an IFD of ImageType `Macro` and one without a
    description are left out of the hierarchy; 96 dots per inch gives no unit and no translation."""
    _, out = built_in(str(paths.of("qptiff").fixtures / "qptiff_fl_uint16_lzw_bigtiff.qptiff"), "u")
    ir = ir_of(out)
    d = docs(out)
    ms = d["zarr.json"]["attributes"]["ome"]["multiscales"][0]
    assert "name" not in ms
    assert [a.get("unit") for a in ms["axes"]] == [None, None, None]
    assert ms["datasets"][1]["coordinateTransformations"] == [{"type": "scale", "scale": [1, 2.0, 2.0]}]
    assert out.summary["levels"] == [[2, 64, 80], [2, 32, 40]]
    elements = {ir.path(i) for i in range(len(ir))}
    assert "ifds/5/strips" in elements
    assert "ifds/6/strips" in elements  # the ignored images' strips


def test_a_stream_past_its_tile_decodes_to_the_tile():
    """§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#41-data-types-and-codecs>:
    the first tile of qptiff_fl_lzw_narrow_eoi.qptiff ends with its end code one bit too narrow,
    as some Vectra scanners write (code 514 to a reader), so a whole-stream decode gives 1026
    bytes for a 1024-byte tile; the codec decodes into the chunk's size and gives the tile."""
    path = paths.of("qptiff").fixtures / "qptiff_fl_lzw_narrow_eoi.qptiff"
    _, out = built_in(str(path), "u")
    part, = out.refs["0/c/0/0"]
    assert isinstance(part, tuple)
    assert len(part) == 2
    offset, length = part
    stream = path.read_bytes()[offset:offset + length]
    assert len(imagecodecs.lzw_decode(stream)) == 1026
    # cast: imagecodecs' stub omits the numpy array `out` the codec takes
    assert len(imagecodecs.lzw_decode(stream, out=cast("bytearray", np.empty(1024, np.uint8)))) == 1024
    # test_levels_read_as_tifffile_decodes_them reads it through zarr and compares with tifffile


@pytest.mark.parametrize("name", sorted(REJECTED))
def test_rejects(name):
    path = paths.of("qptiff").fixtures / f"edge_reject_qptiff_{name}.qptiff"
    with pytest.raises(Rejected) as e:
        built_in(str(path), "u")
    assert str(e.value).startswith(REJECTED[name])


def test_a_tiff_and_an_ndpi_are_not_qptiff():
    for file in ("tiff/jpeg_gray.tif", "ndpi/ndpi_levels.ndpi"):
        fmt, _ = built_in(str(paths.fixture(file)), "u")
        assert fmt != "qptiff"


def test_padding_of_more_than_2_22_bytes_refuses(tmp_path):
    """§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#42-tiles-and-strips>:
    the TIFF convention's budget on the padding of a short last strip applies to QPTIFF too, as
    `qptiff.max_padding`."""
    path = tmp_path / "big.qptiff"
    desc = "<PerkinElmer-QPI-ImageDescription><ImageType>FullResolution</ImageType></PerkinElmer-QPI-ImageDescription>"
    tifffile.imwrite(path, np.zeros((1101, 4096), np.uint8), rowsperstrip=1100, compression="lzw", metadata=None,
                     software="PerkinElmer-QPI", description=desc)
    with pytest.raises(BudgetExceeded, match="pads its last LZW strip with 4501504 zero bytes, more than 4194304") as e:
        built_in(str(path), "u")
    assert e.value.limit == "qptiff.max_padding"


def test_a_level_that_cannot_be_padded_is_left_out_whatever_it_lacks(tmp_path):
    """§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#42-tiles-and-strips>:
    a reduced level in Deflate strips whose last strip is short is left out, however many bytes
    it lacks of its chunk (the limit on the padding is on strips that are padded)."""
    path = tmp_path / "dropped.qptiff"

    def desc(kind):
        return f"<PerkinElmer-QPI-ImageDescription><ImageType>{kind}</ImageType></PerkinElmer-QPI-ImageDescription>"

    with tifffile.TiffWriter(path, bigtiff=True) as tif:
        tif.write(np.zeros((2304, 8192), np.uint8), tile=(512, 512), compression="zlib", metadata=None,
                  software="PerkinElmer-QPI", description=desc("FullResolution"))
        tif.write(np.zeros((1101, 4096), np.uint8), rowsperstrip=1100, compression="zlib", metadata=None,
                  software="PerkinElmer-QPI", description=desc("ReducedResolution"))
    _, out = built_in(str(path), "u")
    assert json.loads(out.bytes_entries["zarr.json"])["attributes"]["ome"]["multiscales"][0]["datasets"] == [
        {"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1.0, 1.0]}]}]


def test_an_lzw_tail_that_would_read_more_than_2_24_bytes_refuses(tmp_path):
    """§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#42-tiles-and-strips>:
    the TIFF convention's budget on the bytes of a short last LZW strip read for its tail applies to
    QPTIFF too, as `qptiff.max_tail_read`."""
    path = tmp_path / "long.qptiff"
    desc = "<PerkinElmer-QPI-ImageDescription><ImageType>FullResolution</ImageType></PerkinElmer-QPI-ImageDescription>"
    tifffile.imwrite(path, np.zeros((1900, 8192), np.uint8), rowsperstrip=1200, compression="lzw", metadata=None,
                     software="PerkinElmer-QPI", description=desc)
    with tifffile.TiffFile(path) as tf:
        counts = tf.pages.first.tags["StripByteCounts"]
        size = counts.valuebytecount // counts.count
        at_last = counts.valueoffset + (counts.count - 1) * size
        last_offset, last_count = tf.pages.first.dataoffsets[-1], tf.pages.first.databytecounts[-1]
    b = bytearray(path.read_bytes())
    assert last_offset + last_count == len(b)  # the last strip ends the file
    b += bytes(2**24)  # after its stream, so that its byte count can claim them
    b[at_last:at_last + size] = (last_count + 2**24).to_bytes(size, "little")
    path.write_bytes(b)
    with pytest.raises(BudgetExceeded, match=f"last LZW strip would be read up to {last_count + 2**24} bytes") as e:
        built_in(str(path), "u")
    assert e.value.limit == "qptiff.max_tail_read"
