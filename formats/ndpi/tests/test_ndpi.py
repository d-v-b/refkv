"""NDPI on the IR (formats/ndpi/spec.md): the Rust TIFF parser with NDPI's refinement and the
NDPI projection against the frozen profile, the references to the file, the header's data sources, and
the hostile probes (gen_probes.py)."""

import importlib.util
import json
import struct

import imagecodecs
import numpy as np
import paths
import pytest
import tifffile
import zarr
from ir_helpers import REVISED, as_the_reference, assert_references_the_file, same_hierarchy, zarrified
from outputs import built_in, ir_of
from refkv_reference import virtualize  # the frozen reference (ir_helpers)

from refkv._narrow import at, mapping, ndarray, sequence, string
from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.zarr import ZarrStore
from refkv.zarrify import Rejected
from refkv.zarrify import zarrify as shipped

NDPIS = sorted(paths.of("ndpi").fixtures.iterdir())


@pytest.mark.parametrize("path", [p for p in NDPIS if p.name not in REVISED], ids=lambda p: p.name)
def test_projects_as_today(path, tmp_path):
    as_the_reference(path, tmp_path, "ndpi")


def test_omero_is_rgb():
    """§4 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>: the
    JPEG strips decode to RGB, so `omero` has R, G and B, each with uint8's range as its window."""
    _, out = built_in(str(paths.of("ndpi").fixtures / "ndpi_levels.ndpi"), "u")
    ome = json.loads(out.bytes_entries["zarr.json"])["attributes"]["ome"]
    window = {"min": 0, "max": 255, "start": 0, "end": 255}
    assert ome["omero"] == {"channels": [{"label": label, "color": c, "active": True, "window": window}
                                         for label, c in (("R", "FF0000"), ("G", "00FF00"), ("B", "0000FF"))]}


def test_header_pieces_are_data_sources():
    """§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>: the
    header before and after SOF0 are data sources, one per distinct byte string in order of
    first use, shared by every chunk and level; the strip's own SOF0, which each chunk
    replaces, is in the file the output references whole (the strip is an element of the IR)."""
    path = paths.of("ndpi").fixtures / "ndpi_levels.ndpi"
    _, out = built_in(str(path), "https://data.test/x.ndpi")
    data = list(out.data)
    assert [out.data[d] for d in data] == list(range(1, len(data) + 1))
    file = path.read_bytes()
    used = set()
    for key, ranges in out.refs.items():
        if key.startswith("refkv_source/") or len(ranges) == 1:  # the file, or a whole strip
            continue
        before, sof, after = ranges[:3]
        assert isinstance(before, tuple), key
        assert len(before) == 3, key
        assert isinstance(after, tuple), key
        assert len(after) == 3, key
        head, tail = data[before[0] - 1], data[after[0] - 1]
        assert before[1:] == (0, len(head)), key
        assert after[1:] == (0, len(tail)), key
        assert isinstance(sof, bytes), key
        strip = ranges[3]
        assert isinstance(strip, tuple), key
        assert len(strip) == 2, key
        p = file.rfind(head + b"\xff\xc0" + sof[2:4], 0, strip[0])  # this level's strip
        assert head.startswith(b"\xff\xd8"), key
        assert p >= 0, key
        assert file[p + len(head) + len(sof):].startswith(tail), key
        used |= {before[0], after[0]}
    assert used == set(range(1, len(data) + 1))


def test_every_ifd_and_high_word_is_an_element():
    """formats/ndpi/source-model.md
    <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/source-model.md#elements>: the 12-byte
    header, each IFD's entries and their high words, the pointer tags' IFDs read in
    NDPI's layout, a duplicate tag, and the strips."""
    ir = ir_of(built_in(str(paths.of("ndpi").fixtures / "ndpi_pointers.ndpi"), "u")[1])
    elements = {ir.path(i): i for i in range(len(ir))}
    assert ir.extent(elements["header"]) == (0, 12)
    assert ir.type(elements["header/first_ifd"]) == "<u8"
    for p in ("ifds/1/exif", "ifds/1/ifd_65449", "ifds/1/tags/65420~1", "ifds/1/tags/65500/high", "ifds/1/strips/0",
              "ifds/0/next_ifd"):
        assert p in elements, p
    assert ir.type(elements["ifds/0/next_ifd"]) == "<u8"
    assert ir.type(elements["ifds/1/tags/65500/high"]) == "<u4"


def test_reads_only_the_values_it_uses():
    """§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>: the
    values of an IFD that is not a level are not checked, so the macro image's McuStarts
    (LONG8, above 2^53 - 1) does not reject."""
    _, out = built_in(str(paths.of("ndpi").fixtures / "ndpi_unused_values.ndpi"), "u")
    assert out.summary["levels"] == [[3, 48, 64]]


def test_a_frame_not_the_level_size_gets_the_level_size(tmp_path):
    """§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>
    (d-v-b/refkv#100): of edge_ndpi_frames.ndpi's strips without McuStarts, level 0's frame is its
    size, and its chunk the strip; level 1's is one row short and level 2's two columns wider,
    in the same MCU rows and columns, so their chunks are the strip with the level's height and
    width in its SOF0, and read through zarr as that stream decodes, at the level's size. The
    last IFD's frame is short by a whole MCU row: it is not a level. The IR still covers the
    file."""
    path = paths.of("ndpi").fixtures / "edge_ndpi_frames.ndpi"
    data = path.read_bytes()
    _, out = built_in(str(path), "u")
    assert out.summary["levels"] == [[3, 48, 64], [3, 23, 40], [3, 12, 18]]
    g = zarr.open_group(ZarrStore(shipped(str(path))), mode="r", zarr_format=3)
    for level, (h, w) in enumerate([(48, 64), (23, 40), (12, 18)]):
        parts = out.refs[f"{level}/c/0/0/0"]
        if level == 0:
            span, = parts
            assert isinstance(span, tuple)
            assert len(span) == 2
            offset, length = span
            strip = data[offset:offset + length]
            want = imagecodecs.jpeg_decode(strip)
        else:
            head, size, tail = parts
            assert isinstance(head, tuple)
            assert len(head) == 2
            assert isinstance(tail, tuple)
            assert len(tail) == 2
            (offset, at), (rest, length) = head, tail
            assert size == struct.pack(">HH", h, w)
            assert isinstance(size, bytes)
            assert rest == offset + at + 4
            strip = data[offset:rest + length]
            assert strip[at - 5:at - 3] == b"\xff\xc0"  # the strip's own SOF0
            want = imagecodecs.jpeg_decode(strip[:at] + size + strip[at + 4:])
        assert want.shape == (h, w, 3)
        got = ndarray(g.get_array(str(level))[...])
        assert np.array_equal(got, np.moveaxis(want, -1, 0))
    assert_references_the_file(out, data, tmp_path)


def test_a_level_0_frame_with_other_mcu_rows_is_rejected():
    """§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>: a
    level 0 whose frame needs other MCU rows than its size is rejected."""
    with pytest.raises(Rejected, match="NDPI level 0's JPEG frame of 64 × 16 pixels has other MCU rows"):
        built_in(str(paths.of("ndpi").fixtures / "edge_reject_ndpi_frame.ndpi"), "u")


JPEGXR_SLIDES = {
    # name: (data type, samples, levels' shapes and chunk shapes, label, root's source metadata,
    # the chunks of tiles of byte count 0)
    "ndpi_jpegxr_gray16.ndpi": ("uint16", 1, [([1, 100, 160], [1, 64, 64]), ([1, 50, 80], [1, 32, 32]),
                                              ([1, 25, 40], [1, 25, 40])],
                                "TxRed", {"Fluorescence": "TxRed", "Wavelength": 650.0, "ExposureTime": 1024000},
                                {"1/c/0/1/1"}),
    "ndpi_jpegxr_rgb.ndpi": ("uint8", 3, [([3, 60, 90], [3, 32, 48]), ([3, 30, 45], [3, 30, 45])], None, None,
                             set()),
    # 24bppBGR, decoding in R, G, B order too; level 0 a single tile, in line, whose high tables
    # hold its entries' high words
    "ndpi_jpegxr_bgr.ndpi": ("uint8", 3, [([3, 32, 48], [3, 32, 48]), ([3, 8, 12], [3, 8, 12])], None, None, set()),
    # a Fluorescence of 4 bytes, out of line, as NDPI stores every ASCII value
    "ndpi_jpegxr_cy5.ndpi": ("uint16", 1, [([1, 16, 24], [1, 16, 24])], "Cy5",
                             {"Fluorescence": "Cy5", "Wavelength": 670.0}, set()),
}


def test_jpegxr_levels_are_their_streams_pixels(tmp_path):
    """§3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>, §4
    <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image> (d-v-b/refkv#123):
    a JPEG XR level, tiled or in one strip, has the data type and samples of its streams' pixel
    format, not the 8-bit YCbCr its tags say; each tile (with its high bytes) or the strip is a
    chunk as it is, one of byte count 0 none; `omero` is R, G, B or the one channel labeled
    with the Fluorescence, the windows the type's range; the root's source metadata is level 0's
    acquisition tags. Read through zarr, each chunk is its stream as imagecodecs decodes it, an
    RGB slide's samples in R, G, B order (the fixtures' red is the brightest, blue the darkest),
    and the IR covers the file."""
    for name, (data_type, samples, levels, label, own, absent) in JPEGXR_SLIDES.items():
        path = paths.of("ndpi").fixtures / name
        data = path.read_bytes()
        _, out = built_in(str(path), "u")
        root = json.loads(out.bytes_entries["zarr.json"])["attributes"]
        assert root["refkv_zarrified"].get("ndpi") == own, name
        top = 255 if data_type == "uint8" else 65535
        window = {"min": 0, "max": top, "start": 0, "end": top}
        names = [("R", "FF0000"), ("G", "00FF00"), ("B", "0000FF")] if samples == 3 else [(label or "C0", "FFFFFF")]
        assert root["ome"]["omero"]["channels"] == [{"label": n, "color": c, "active": True, "window": window}
                                                    for n, c in names], name
        g = zarr.open_group(ZarrStore(shipped(str(path))), mode="r", zarr_format=3)
        for li, (shape, chunk) in enumerate(levels):
            meta = json.loads(out.bytes_entries[f"{li}/zarr.json"])
            assert (meta["shape"], meta["data_type"], meta["chunk_grid"]["configuration"]["chunk_shape"]) == (
                shape, data_type, chunk), (name, li)
            codecs = [c["name"] for c in meta["codecs"]]
            assert codecs == (["transpose", "imagecodecs_jpegxr"] if samples == 3 else ["imagecodecs_jpegxr"]), name
            got = ndarray(g.get_array(str(li))[...])
            if samples == 3:
                means = got.reshape(3, -1).mean(axis=1)
                assert means[0] > means[1] > means[2], (name, li, means)
            down, across = -(-shape[1] // chunk[1]), -(-shape[2] // chunk[2])
            for row in range(down):
                for col in range(across):
                    key = f"{li}/c/0/{row}/{col}"
                    region = got[:, row * chunk[1]:(row + 1) * chunk[1], col * chunk[2]:(col + 1) * chunk[2]]
                    assert (key not in out.refs) == (key in absent), key
                    if key in absent:  # a tile of byte count 0: the fill value
                        assert not region.any(), key
                        continue
                    span, = out.refs[key]
                    assert isinstance(span, tuple)
                    assert len(span) == 2
                    offset, length = span
                    want = imagecodecs.jpegxr_decode(data[offset:offset + length])
                    want = np.moveaxis(want if want.ndim == 3 else want[..., None], -1, 0)
                    assert np.array_equal(region, want[:, :region.shape[1], :region.shape[2]]), key
        assert_references_the_file(out, data, tmp_path, f"{path.stem}.vzip")


JPEGXR = 22610  # Hamamatsu's Compression for JPEG XR (tifffile's JPEGXR_NDPI)
# the tags of level 0's acquisition the root's source metadata records (§5
# <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#5-source-metadata>)
ACQUISITION = {65434: "Fluorescence", 65451: "Wavelength", 65454: "ExposureTime"}


def first_compression(path) -> int:
    with tifffile.TiffFile(path) as tf:
        return tf.pages.first.compression


JPEGXR_FILES = [p for p in NDPIS if "reject" not in p.name and first_compression(p) == JPEGXR]


@pytest.mark.parametrize("path", JPEGXR_FILES, ids=lambda p: p.name)
def test_a_jpegxr_levels_type_samples_and_chunks_are_its_streams(path, tmp_path):
    """§3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>: a JPEG XR level
    (one a Magnification, its planes the streams of its first image) has the data type and samples
    imagecodecs decodes its first stream to, and chunks of that stream's size, whatever its tags
    say; §5 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#5-source-metadata>: the
    root's source metadata is level 0's acquisition tags, as tifffile reads them, and one channel's
    label is the Fluorescence (`C0` without one)."""
    _, root, _ = zarrified(path, tmp_path, "ndpi")
    with tifffile.TiffFile(path) as tf, path.open("rb") as f:
        images = [p for p in tf.pages if isinstance(p, tifffile.TiffPage) and p.tags[65421].value > 0]
        levels = list({p.tags[65421].value: p for p in reversed(images)}.values())[::-1]
        for li, page in enumerate(levels):
            k = next(i for i, n in enumerate(page.databytecounts) if n > 0)
            f.seek(page.dataoffsets[k])
            stream = imagecodecs.jpegxr_decode(f.read(page.databytecounts[k]))
            a = root.get_array(str(li))
            assert (a.dtype, a.shape[0]) == (stream.dtype, 1 if stream.ndim == 2 else stream.shape[2]), li
            assert a.chunks[-2:] == stream.shape[:2], li
        want = {name: levels[0].tags[code].value for code, name in ACQUISITION.items() if code in levels[0].tags}
    own = mapping(mapping(root.attrs["refkv_zarrified"]).get("ndpi", {}))
    assert {name: own[name] for name in ACQUISITION.values() if name in own} == want
    channels = sequence(at(root.attrs, "ome", "omero", "channels"))
    if len(channels) == 1:
        assert at(channels[0], "label") == want.get("Fluorescence", "C0")


# tifffile's axes, by its letters (a page's samples are the channels)
AXIS = {"Z": "z", "Y": "y", "X": "x", "S": "c"}
# the slides whose levels are compared elsewhere than with tifffile, and where: a strip of one
# 16-bit gray sample, which tifffile reads as three, against imagecodecs. (An `edge_` slide is
# compared between the implementations, by tools/compare.py.)
ELSEWHERE = {"ndpi_jpegxr_cy5.ndpi": "test_jpegxr_levels_are_their_streams_pixels"}
COMPARED = [p for p in NDPIS if not p.name.startswith("edge_") and "reject" not in p.name and p.name not in ELSEWHERE]


def focal_offset(page: tifffile.TiffPage) -> int:
    return page.tags[65424].value


@pytest.mark.parametrize("path", COMPARED, ids=lambda p: p.name)
def test_every_level_reads_as_tifffile_reads_it(path, tmp_path):
    """§3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>: the levels are
    the images of a positive Magnification (65421) but those the root's `LeftOut` lists, one level a
    Magnification, its planes by ascending focal offset (65424). Every level, read through
    zarr-python, is its pages as tifffile reads them, of the same data type, a single sample the
    `c` axis of length 1. The output references the file whole (`zarrified`)."""
    _, g, _ = zarrified(path, tmp_path, "ndpi")
    own = mapping(mapping(g.attrs["refkv_zarrified"]).get("ndpi", {}))
    left_out = {at(e, "ifd") for e in sequence(own.get("LeftOut", []))}
    ms = mapping(at(g.attrs, "ome", "multiscales", 0))
    names = [string(at(a, "name")) for a in sequence(ms["axes"])]
    by_magnification: dict[float, list[tifffile.TiffPage]] = {}
    with tifffile.TiffFile(path) as tf:
        for i, page in enumerate(tf.pages):
            assert isinstance(page, tifffile.TiffPage)
            if page.tags[65421].value > 0 and i not in left_out:
                by_magnification.setdefault(page.tags[65421].value, []).append(page)
        want = []
        for pages in by_magnification.values():
            # a level of one image needs no focal offset
            ordered = sorted(pages, key=focal_offset) if len(pages) > 1 else pages
            planes = [a if a.ndim == 3 else a[..., None] for a in (p.asarray() for p in ordered)]
            want.append((np.stack(planes), "ZYXS") if len(planes) > 1 else (planes[0], "YXS"))
    datasets = sequence(ms["datasets"])
    assert len(datasets) == len(want)
    for d, (data, axes) in zip(datasets, want, strict=True):
        letters = [AXIS[a] for a in axes]
        level = np.transpose(data, [letters.index(a) for a in names])
        got = ndarray(g.get_array(string(at(d, "path")))[...])
        assert got.dtype == level.dtype, at(d, "path")
        assert np.array_equal(got, level), at(d, "path")


FOCAL = {
    # name: axes, each level's shape, chunk shape and pages (main-chain IFDs) along z, the root's
    # FocalOffsets and LeftOut as (ifd, reason, offset), z's scale, its translation, whether z has a unit
    "ndpi_focal_planes.ndpi": ("czyx", [([3, 3, 1040, 1152], [3, 1, 1024, 1024], [3, 0, 5]),
                                        ([3, 3, 192, 256], [3, 1, 192, 256], [4, 1, 6])],
                               [-2000, 0, 2000], [(2, "offsets", 0)], 2.0, -2.0, True),
    "ndpi_focal_uneven.ndpi": ("czyx", [([3, 3, 48, 64], [3, 1, 48, 64], [4, 0, 2]),
                                        ([3, 3, 24, 32], [3, 1, 24, 32], [5, 1, 3])],
                               [-1000, 0, 3000], [(6, "size", 5000), (7, "chunks", 6000), (8, "duplicate", 3000),
                                                  (9, "no_offset", None), (10, "no_offset", None)], 1.0, 0.0, False),
    "ndpi_focal_jpegxr.ndpi": ("czyx", [([1, 2, 60, 80], [1, 1, 32, 32], [0, 2]),
                                        ([1, 2, 30, 40], [1, 1, 30, 40], [1, 3])],
                               [-500, 500], [], 1.0, -0.5, True),
    "edge_ndpi_focal_coarse.ndpi": ("czyx", [([3, 3, 40, 48], [3, 1, 40, 48], [1, 2, 3])],
                                    [-100, 0, 100], [(0, "offsets", 0)], 0.1, -0.1, True),
    "edge_ndpi_focal_sizes.ndpi": ("cyx", [([3, 192, 256], [3, 192, 256], [0])],
                                   None, [(1, "size", None)], None, None, False),
}


def test_focal_planes_are_the_z_axis(tmp_path):
    """§3 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#3-levels>, §4
    <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#4-the-image>: the images of one
    Magnification are a level's planes, by ascending tag 65424, each read through zarr as tifffile
    reads its page; `z` comes after `c`, with a scale and translation from evenly spaced offsets only,
    and the offsets and the images left out, with why, are in the source metadata; the levels'
    scales are from the first image's, which may be left out, and the IR covers the file."""
    for name, (axes, levels, offsets, left_out, scale, start, unit) in FOCAL.items():
        path = paths.of("ndpi").fixtures / name
        data = path.read_bytes()
        fmt, out = built_in(str(path), "u")
        assert fmt == "ndpi", name
        attrs = json.loads(out.bytes_entries["zarr.json"])["attributes"]
        own = attrs["refkv_zarrified"].get("ndpi", {})
        assert own.get("FocalOffsets") == offsets, name
        got = [(e["ifd"], e["reason"], e.get("offset")) for e in own.get("LeftOut", [])]
        assert got == left_out, name
        ms = attrs["ome"]["multiscales"][0]
        assert [a["name"] for a in ms["axes"]] == list(axes), name
        z_units = [a.get("unit") for a in ms["axes"] if a["name"] == "z"]
        assert z_units == ([("micrometer" if unit else None)] if scale else []), name
        assert [d["path"] for d in ms["datasets"]] == [str(i) for i in range(len(levels))], name
        g = zarr.open_group(ZarrStore(shipped(str(path))), mode="r", zarr_format=3)
        with tifffile.TiffFile(path) as tf:
            first = tf.pages.first
            for li, (shape, chunk, pages) in enumerate(levels):
                meta = json.loads(out.bytes_entries[f"{li}/zarr.json"])
                assert (meta["shape"], meta["chunk_grid"]["configuration"]["chunk_shape"]) == (shape, chunk), (name, li)
                assert meta["dimension_names"] == list(axes), (name, li)
                transforms = ms["datasets"][li]["coordinateTransformations"]
                resolution, denominator = first.tags[282].value  # per centimeter
                assert transforms[0]["scale"][-1] == pytest.approx(
                    10000 / (resolution / denominator) * first.imagewidth / shape[-1]), (name, li)
                if scale is not None:
                    assert transforms[0]["scale"][1] == pytest.approx(scale), (name, li)
                    assert transforms[1]["translation"][1] == pytest.approx(start), (name, li)
                a = ndarray(g.get_array(str(li))[...])
                assert a.shape == tuple(shape), (name, li)
                for z, page in enumerate(pages):
                    want = tf.pages[page].asarray()
                    want = np.moveaxis(want if want.ndim == 3 else want[..., None], -1, 0)
                    plane = a[:, z] if "z" in axes else a
                    assert np.array_equal(plane, want), (name, li, z)
        assert_references_the_file(out, data, tmp_path, f"{path.stem}.vzip")


def test_focal_planes_share_the_data_sources_of_their_headers():
    """§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>: chunks are
    keyed by plane, and a level left out adds no data source: the planes of a level have one header."""
    _, out = built_in(str(paths.of("ndpi").fixtures / "ndpi_focal_planes.ndpi"), "u")
    keys = {k for k in out.refs if k[0].isdigit()}
    assert keys == {f"0/c/0/{z}/{u}/{v}" for z in range(3) for u in range(2) for v in range(2)} | {
        f"1/c/0/{z}/0/0" for z in range(3)}
    assert len(out.data) == 3  # before SOF0, once; after it, once per restart interval


def test_a_tiff_is_not_ndpi():
    fmt, _ = built_in(str(paths.of("tiff").fixtures / "jpeg_gray.tif"), "u")
    assert fmt == "tiff"


ACCEPTED = {"ndpi_high_bytes.ndpi", "ndpi_high_pointer.ndpi", "ndpi_intervals_256x256.ndpi",
            "ndpi_loop_pointers.ndpi", "ndpi_many_ifds.ndpi", "ndpi_overlap.ndpi"}  # at the tests' sizes


def test_probes_decide_as_today(probes):
    """NDPI's hostile probes (gen_probes.py): loops, huge counts and offsets are rejected where
    today rejects them; pointer loops and overlapping extents are aliases; many intervals and
    McuStartsHighBytes are projected as today; every IR the parser returns is checked."""
    names = sorted(p.name for p in probes.glob("ndpi_*"))
    assert set(names) >= ACCEPTED
    assert len(names) == 13
    for name in names:
        path, url = probes / name, f"https://data.test/{name}"
        if name not in ACCEPTED:
            with pytest.raises(Rejected):
                virtualize(str(path), url)
            with pytest.raises(Rejected):
                built_in(str(path), url)
            continue
        _, today = virtualize(str(path), url)
        fmt, out = built_in(str(path), url)
        ir = ir_of(out)
        assert fmt == "ndpi", path.name
        ir.check()
        same_hierarchy(today, out)


def budget_inputs():
    """formats/ndpi/tests/budget_inputs.py, the builders of the inputs below."""
    spec = importlib.util.spec_from_file_location("ndpi_budget_inputs", paths.of("ndpi").tests / "budget_inputs.py")
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.mark.parametrize(("make", "name", "raised"), [("long_frame_header", "ndpi.max_frame_read", 2**21),
                                                      ("long_stream_header", "ndpi.max_stream_read", 2**20)])
def test_a_header_past_its_default_budget_refuses_and_raised_is_read(tmp_path, make, name, raised):
    """§7 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#7-ndpi-profile>: a strip's
    frame header more than 2^20 bytes in, and a JPEG XR stream's header more than 2^16 bytes in,
    refuse the input naming their budgets, `ndpi.max_frame_read` and `ndpi.max_stream_read`; with
    the budget raised the header is read and described."""
    path = getattr(budget_inputs(), make)(tmp_path, 1 << (20 if make == "long_frame_header" else 16))
    with pytest.raises(BudgetExceeded) as e:
        shipped(str(path))
    assert e.value.limit == name
    with read(path, limits={name: raised}) as parsed:
        ifd = at(parsed.description, "ifds", 0)
        header = at(ifd, "jpeg_frame") if make == "long_frame_header" else at(ifd, "jpegxr", "header")
        assert header is not None
    assert shipped(str(path), limits={name: raised}).info["format"] == "ndpi"


def test_a_fluorescence_longer_than_1024_bytes_is_kept_whole(tmp_path):
    """§5 <https://github.com/d-v-b/refkv/blob/main/formats/ndpi/spec.md#5-source-metadata>: level 0's
    Fluorescence of 3000 bytes is in the root's source metadata whole; past 256 bytes it does not
    label the channel, which is `C0`."""
    path = budget_inputs().long_fluorescence(tmp_path, 3000)
    _, out = built_in(str(path), "u")
    root = json.loads(out.bytes_entries["zarr.json"])["attributes"]
    want = "".join(chr(65 + k % 26) for k in range(3000))
    assert root["refkv_zarrified"]["ndpi"]["Fluorescence"] == want
    assert [c["label"] for c in root["ome"]["omero"]["channels"]] == ["C0"]
