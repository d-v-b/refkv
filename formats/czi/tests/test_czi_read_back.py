"""The CZI fixtures zarrified and read back through zarr-python, against the file as czifile and
pylibCZIrw (ZEISS libCZI) read it: each subblock's chunks against czifile's pixels of the subblock
and their place against its directory entry, and each full-resolution level of a pixel type libCZI
composites against libCZI's composite of its scene and plane (formats/czi/spec.md §4.3
<https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#43-image-arrays> and §4.4
<https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#44-tiles>)."""

import json
import re
import struct
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import czifile
import imagecodecs
import numpy as np
import paths
import pytest
import zarr
from ir_helpers import zarrified
from test_czi import CZIS
from test_czi_stored import HEAD, JPEG, LJPEG, UNCOMPRESSED, ZSTD0, ZSTD1, chain_of, jpeg_frame, zstd1_header
from zarr.core.buffer import default_buffer_prototype
from zarr.core.sync import sync

from refkv._narrow import ndarray

try:
    from pylibCZIrw import czi as pyczi
except ImportError:  # the free-threaded CI job installs no pylibCZIrw (.github/workflows/ci.yml)
    pyczi = None

# the fixtures the frozen reference reads; and the codec fixtures it reads otherwise
# (formats/czi/conformance/revised.txt), whose subblocks the subblock test reads alike
FILES = [p for p in CZIS if "reject" not in p.name]
CODECS = [paths.of("czi").fixtures / f"czi_{n}.czi" for n in ("codec_unplaced", "jpeg_12bit", "ljpeg", "lzw")]
# each pixel type's data type and samples
TYPES = {0: ("u1", 1), 1: ("<u2", 1), 2: ("<f4", 1), 3: ("u1", 3), 4: ("<u2", 3), 8: ("<f4", 3), 9: ("u1", 4),
         10: ("<c8", 1), 11: ("<c8", 3), 12: ("<i4", 1), 13: ("<f8", 1)}
# the compressions whose samples of three or four the file stores as B, G, R(, A), which czifile gives as R, G, B
BGR = (0, 2, 5, 6)
# the pixel types libCZI composites, by the level's data type and samples
LIBCZI = {("uint8", 1): "Gray8", ("uint16", 1): "Gray16", ("float32", 1): "Gray32Float", ("uint8", 3): "Bgr24",
          ("uint16", 3): "Bgr48"}
CHUNK = re.compile(r"((?:[0-9]+/[0-9]+)|(?:tiles/[0-9]+))/c/([0-9/]+)")
# the dimensions that select a series, in the order of its key
SERIES = "SBHIRV"
# the pixel types a lossless JPEG stream may code: Gray8 and Gray16
LOSSLESS = (0, 1)


def chunk_place(doc: dict, index: list[int]) -> tuple[list[int], list[int]]:
    """The start and shape of the chunk at `index` of an array's regular or rectilinear grid."""
    g, shape = doc["chunk_grid"], doc["shape"]
    if g["name"] == "regular":
        cs = g["configuration"]["chunk_shape"]
        return ([i * c for i, c in zip(index, cs, strict=True)],
                [min(c, s - i * c) for i, c, s in zip(index, cs, shape, strict=True)])
    starts, sizes = [], []
    for i, lengths, s in zip(index, g["configuration"]["chunk_shapes"], shape, strict=True):
        flat = [lengths] * -(-s // lengths) if isinstance(lengths, int) else [
            n for x in lengths for n in ([x[0]] * x[1] if isinstance(x, list) else [x])]
        starts.append(sum(flat[:i]))
        sizes.append(min(flat[i], s - starts[-1]))
    return starts, sizes


@dataclass
class Placed:
    """A subblock as czifile reads it, and the array and chunks (its row bands, in order) that hold it."""

    entry: czifile.CziDirectoryEntryDV
    segment: czifile.CziSubBlockSegmentData
    array: str
    keys: list[list[int]]


def placed(out, c: czifile.CziFile) -> tuple[list[Placed], list[czifile.CziDirectoryEntryDV], set[str]]:
    """Each subblock czifile lists that an array holds, found by where its chunks' first ranges
    start in the file (within the subblock's data, past a Zstd header); the entries of the subblocks
    no array holds; and the chunk keys that no subblock holds. A chunk's first range is of source 0,
    the file, an (offset, length) pair; a range of a data source is no subblock's."""
    starts: dict[int, list[tuple[str, list[int]]]] = {}
    for key, parts in out.refs.items():
        m = CHUNK.fullmatch(key)
        if m and parts and isinstance(parts[0], tuple) and len(parts[0]) == 2:
            starts.setdefault(parts[0][0], []).append((m[1], list(map(int, m[2].split("/")))))
    held, unplaced, unheld = [], [], {k for k in out.refs if CHUNK.fullmatch(k)}
    for e in c.subblock_directory:
        sb = e.read_segment_data(c)
        assert isinstance(sb, czifile.CziSubBlockSegmentData), "a deleted segment"
        hits = [h for o in range(sb.data_offset, sb.data_offset + 4) for h in starts.get(o, [])]
        if not hits:
            unplaced.append(e)
            continue
        array = hits[0][0]
        keys = sorted(idx for o, hs in starts.items() if sb.data_offset <= o < sb.data_offset + sb.data_size
                      for a, idx in hs if a == array)
        unheld -= {f"{array}/c/" + "/".join(map(str, k)) for k in keys}
        held.append(Placed(e, sb, array, keys))
    return held, unplaced, unheld


def dimension_entries(file: bytes, e: czifile.CziDirectoryEntryDV) -> dict[str, tuple[int, int, int]]:
    """The Start, Size and StoredSize of each of the directory entry's dimension entries, by its
    letter, as the file's bytes hold them (formats/czi/spec.md §2.3
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#23-the-subblock-directory>:
    czifile's `dims` lack `S` and `M`, and add the samples, which it calls `S`)."""
    entries = {}
    for j in range(e.dimensions_count):
        at_ = e.offset + 32 + 20 * j
        start, size, _, stored = struct.unpack_from("<iifi", file, at_ + 4)
        entries[file[at_:at_ + 4].rstrip(b"\0").decode()] = (start, size, stored)
    return entries


def is_unplaced(file: bytes, c: czifile.CziFile, e: czifile.CziDirectoryEntryDV) -> bool:
    """Whether the subblock is unplaced, by the file's bytes (formats/czi/spec.md §3.2
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#32-conforming-and-unplaced-subblocks>):
    its copy of its entry is not the directory's, or its data has no coded size by its stream's
    header (§7.4 <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#74-codec-headers>).
    The headers are read by test_czi_stored's `chain_of`, whose rules are the profile's but for two
    it allows and the profile does not: a Zstandard frame that declares no content size, and a lossless
    JPEG stream of a pixel type other than Gray8 and Gray16."""
    n = 32 + 20 * e.dimensions_count
    if file[e.file_position + 48:e.file_position + 48 + n] != file[e.offset:e.offset + n]:
        return True
    sb = e.read_segment_data(c)
    assert isinstance(sb, czifile.CziSubBlockSegmentData), "not a subblock segment"
    pixel_type, compression = int(e.pixel_type), int(e.compression)
    dtype, samples = TYPES[pixel_type]
    dims = dimension_entries(file, e)
    item = np.dtype(dtype).itemsize
    data = file[sb.data_offset:sb.data_offset + sb.data_size]
    if chain_of(pixel_type, compression, dims["Y"][2] * dims["X"][2] * samples * item, samples, item, data) is None:
        return True
    if compression in (ZSTD0, ZSTD1):
        header = zstd1_header(data) if compression == ZSTD1 else (0, False)
        assert header is not None
        h = data[header[0] + 4]  # the frame header descriptor, after the magic
        return h >> 6 == 0 and not h & 0x20  # no content size field
    if compression in (JPEG, LJPEG):
        frame = jpeg_frame(data[:HEAD])
        assert frame is not None
        return frame.marker == 0xC3 and pixel_type not in LOSSLESS
    return False


def lattices(file: bytes, held: list[Placed]) -> tuple[dict[str, dict[str, int]], dict[str, int]]:
    """Of each image, the least `t`, `c` and `z` of the planes of its levels' subblocks
    (formats/czi/spec.md §4.2 <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#42-images>);
    and of each level, its factor `F`, the largest logical width of its subblocks over their largest
    stored width, which is also their heights' (§3.5
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#35-regular-levels>), all read
    from the directory entries."""
    least: dict[str, dict[str, int]] = {}
    largest: dict[str, list[int]] = {}
    for p in held:
        if p.array.startswith("tiles/"):
            continue
        dims = dimension_entries(file, p.entry)
        lo = least.setdefault(p.array.split("/")[0], {})
        for a in "tcz":
            lo[a] = min(lo.get(a, dims.get(a.upper(), (0,))[0]), dims.get(a.upper(), (0,))[0])
        sizes = (dims["X"][1], dims["X"][2], dims["Y"][1], dims["Y"][2])
        largest[p.array] = [max(x, y) for x, y in zip(largest.get(p.array, sizes), sizes, strict=True)]
    factors = {}
    for array, (wl, w, hl, h) in largest.items():
        assert wl % w == 0, (array, wl, w)
        assert hl == wl // w * h, (array, wl, w, hl, h)
        factors[array] = wl // w
    return least, factors


def assert_placed(file: bytes, out, p: Placed, scale: tuple[float, float] | None,
                  least: dict[str, dict[str, int]], factors: dict[str, int]) -> None:
    """The subblock is where its directory entry puts it: in a tile array, at the array's `x`, `y`,
    `size` and `stored_size`, its plane the array's `planes` plus its index, of the array's series
    `dimensions` (formats/czi/spec.md §4.4
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#44-tiles>); in an image's level,
    of the image's `dimensions`, its plane its index plus the image's least plane (`least`), and,
    where ElementTree reads the pixel size (`scale`), of x and y scales of the level's factor
    (`factors`), at the X and Y Start the level's translation gives (§4.2
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#42-images> and §4.3
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#43-image-arrays>)."""
    dims = dimension_entries(file, p.entry)
    plane = {a: dims.get(a.upper(), (0, 1, 1))[0] for a in "tcz"}
    series = {x: dims[x][0] for x in SERIES if x in dims}
    doc = json.loads(out.bytes_entries[f"{p.array}/zarr.json"])
    axes, samples = doc["dimension_names"], TYPES[int(p.entry.pixel_type)][1]
    start = dict(zip(axes, chunk_place(doc, p.keys[0])[0], strict=True))
    index = {a: start.get(a, 0) // (samples if a == "c" else 1) for a in "tcz"}
    if p.array.startswith("tiles/"):
        s = doc["attributes"]["refkv_zarrified"]["czi"]
        assert (s["x"], s["y"]) == (dims["X"][0], dims["Y"][0]), p.array
        assert s["size"] == [dims["X"][1], dims["Y"][1]], p.array
        assert s["stored_size"] == [dims["X"][2], dims["Y"][2]], p.array
        assert {a: s["planes"][a] + index[a] for a in "tcz"} == plane, (p.array, p.keys)
        assert s.get("dimensions", {}) == series, p.array
        return
    k, level = p.array.split("/")
    group = json.loads(out.bytes_entries[f"{k}/zarr.json"])["attributes"]
    assert group.get("refkv_zarrified", {}).get("czi", {}).get("dimensions", {}) == series, p.array
    assert {a: plane[a] - index[a] for a in "tcz"} == least[k], (p.array, p.keys)
    if scale is None:
        return
    px, py = scale
    sc, tr = group["ome"]["multiscales"][0]["datasets"][int(level)]["coordinateTransformations"]
    factor = factors[p.array]
    assert [sc["scale"][axes.index("x")] / px, sc["scale"][axes.index("y")] / py] == [
        pytest.approx(factor, rel=1e-9)] * 2, p.array
    # the translation is (origin + (factor - 1) / 2) × pixel size, and a chunk at index i of the
    # level's pixels lies at origin + i × factor of the full-resolution frame
    at_ = [tr["translation"][axes.index(a)] / size - (factor - 1) / 2 + start[a] * factor
           for a, size in (("x", px), ("y", py))]
    assert at_ == [pytest.approx(dims["X"][0], abs=1e-6), pytest.approx(dims["Y"][0], abs=1e-6)], (p.array, p.keys)


def by_hand(raw: bytes, doc: dict, shape: list[int]) -> np.ndarray:
    """A chunk decoded without zarr-python, as a reader without rectilinear support would read
    it chunk by chunk (formats/czi/spec.md §7.7
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#77-reading-the-output>)."""
    names = [c["name"] for c in doc["codecs"]]
    order = next((c["configuration"]["order"] for c in doc["codecs"] if c["name"] == "transpose"), None)
    if "imagecodecs_jpeg" in names:
        a = imagecodecs.jpeg8_decode(raw)
    elif "imagecodecs_ljpeg" in names:
        a = imagecodecs.ljpeg_decode(raw)
    elif "imagecodecs_jpegxr" in names:
        a = imagecodecs.jpegxr_decode(raw)
    else:
        b = imagecodecs.zstd_decode(raw) if "zstd" in names else raw
        b = imagecodecs.lzw_decode(b) if "imagecodecs_lzw" in names else b
        if "numcodecs.shuffle" in names:
            b = np.frombuffer(b, "u1").reshape(2, -1).T.tobytes()
        a = np.frombuffer(b, np.dtype(doc["data_type"]).newbyteorder("<"))
    a = np.asarray(a).reshape([shape[i] for i in order] if order else shape)
    return np.transpose(a, np.argsort(order)) if order else a


def chunk_bytes(root: zarr.Group, key: str) -> bytes:
    """The bytes of the chunk at `key`, as the output references them."""
    b = sync(root.store.get(key, default_buffer_prototype()))
    assert b is not None, key
    return b.to_bytes()


@pytest.fixture(autouse=True)
def jxrlib(monkeypatch) -> Iterator[None]:
    """czifile decodes JPEG XR by Windows' codec (WIC) where there is one, which gives a floating-point image as
    16-bit integers, clipped: here it decodes by jxrlib on every system."""
    decoder = czifile.CziCompressionType.decoder
    monkeypatch.setattr(czifile.czifile.imagecodecs, "wic_decode", imagecodecs.jpegxr_decode)
    decoder.cache_clear()  # its choice, made once a process
    yield
    decoder.cache_clear()


def czifile_pixels(p: Placed, hw: tuple[int, int]) -> np.ndarray:
    """czifile's pixels of the subblock, [h, w] or [h, w, samples]; of one czifile cannot reshape for
    the bytes after its pixels, the first pixels' bytes, as czifile reads them."""
    dtype, samples = TYPES[int(p.entry.pixel_type)]
    try:
        a = np.asarray(p.segment.data())
    except ValueError:
        data = p.segment.data(raw=True)
        want = np.frombuffer(data, dtype, count=hw[0] * hw[1] * samples).reshape(*hw, samples)
        return want[..., 0] if samples == 1 else want[..., [2, 1, 0, 3][:samples]]
    a = a.reshape(-1, *a.shape[-3:])[0] if a.ndim > 3 else a
    return a[..., 0] if samples == 1 and a.ndim == 3 else a


@pytest.mark.parametrize("path", FILES + CODECS, ids=lambda p: p.name)
def test_every_subblock_reads_as_czifile_reads_it(path, tmp_path):
    """`subblocks_read_as_czifile` of every accepted fixture and codec fixture."""
    subblocks_read_as_czifile(path, tmp_path)


@pytest.fixture(scope="module")
def big(tmp_path_factory) -> Path:
    """The generator's file of uncompressed subblocks large enough to be cut in row bands
    (`write_fixtures.py --big`, too large to commit)."""
    d = tmp_path_factory.mktemp("czi_big")
    subprocess.run([sys.executable, str(paths.of("czi").generators / "write_fixtures.py"), "--big", str(d)],
                   check=True)
    return d / "czi_big_bands.czi"


def test_row_bands_read_as_czifile_reads_them(big, tmp_path):
    """`subblocks_read_as_czifile` of a file whose subblocks are cut in row bands, each a chunk:
    some held subblock is several chunks, so the bands are checked against czifile's pixels."""
    held = subblocks_read_as_czifile(big, tmp_path)
    assert any(len(p.keys) > 1 for p in held)


def subblocks_read_as_czifile(path: Path, tmp_path: Path) -> list[Placed]:
    """Each subblock an array holds is placed (`is_unplaced`), lies where its directory entry puts
    it (`assert_placed`), and, read through zarr-python over its chunks, is its chunks decoded by
    hand and is czifile's pixels of it, its samples in the order the file stores them (czifile
    gives an uncompressed, LZW or Zstd subblock's B, G, R as R, G, B, and its alpha as 255: the
    alpha is the file's bytes; it has no decoder of lossless JPEG, Compression 3, whose pixels are
    not compared with it); every chunk of an image's level or a tile array is a subblock's; and
    every subblock no array holds is unplaced, its data in the file's bytes alone, which
    `zarrified` checks the output references whole (formats/czi/spec.md §3.2
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#32-conforming-and-unplaced-subblocks>)."""
    out, root, _ = zarrified(path, tmp_path, "czi")
    file = path.read_bytes()
    with czifile.CziFile(path) as c:
        held, unplaced, unheld = placed(out, c)
        assert not unheld
        assert [e.file_position for e in unplaced if not is_unplaced(file, c, e)] == []
        assert [p.array for p in held if is_unplaced(file, c, p.entry)] == []
        scale = xml_scale(metadata_xml(path, c))
        least, factors = lattices(file, held)
        for p in held:
            assert_placed(file, out, p, scale, least, factors)
            doc = json.loads(out.bytes_entries[f"{p.array}/zarr.json"])
            axes = doc["dimension_names"]
            start, size = chunk_place(doc, p.keys[0])
            height = sum(chunk_place(doc, k)[1][axes.index("y")] for k in p.keys)
            got = ndarray(root.get_array(p.array)[tuple(
                slice(s, s + (height if a == "y" else n)) for a, s, n in zip(axes, start, size, strict=True))])
            np.testing.assert_array_equal(got, np.concatenate(
                [by_hand(chunk_bytes(root, f"{p.array}/c/" + "/".join(map(str, k))), doc, chunk_place(doc, k)[1])
                 for k in p.keys], axis=axes.index("y")))
            if "c" in axes:  # samples last
                got = np.moveaxis(got, axes.index("c"), -1)
            got = got.reshape(got.shape[-3:] if "c" in axes else got.shape[-2:])
            pixel_type, compression = int(p.entry.pixel_type), int(p.entry.compression)
            samples = TYPES[pixel_type][1]
            if "c" in axes and samples == 1:
                got = got[..., 0]
            if compression == LJPEG:
                continue
            want = czifile_pixels(p, got.shape[:2])
            if compression in BGR and samples > 1:
                got = got[..., [2, 1, 0, 3][:samples]]
                if pixel_type == 9:
                    if compression == UNCOMPRESSED:
                        raw = np.frombuffer(p.segment.data(raw=True), "u1")[3::4][:got[..., 3].size]
                        np.testing.assert_array_equal(got[..., 3], raw.reshape(got.shape[:2]))
                    got, want = got[..., :3], want[..., :3]
            assert got.shape == want.shape, p.array
            np.testing.assert_array_equal(got, want, err_msg=f"{p.array} {p.keys}")
    return held


def xml_scale(xml: bytes) -> tuple[float, float] | None:
    """(PX, PY) in micrometers, 1 where absent, by ElementTree (not the profile's tag scan); None
    when ElementTree cannot parse the XML."""
    if not xml:
        return 1.0, 1.0
    try:
        root = ET.fromstring(xml.removeprefix(b"\xef\xbb\xbf"))  # noqa: S314 (the fixtures' own XML)
    except ET.ParseError:
        return None
    scale = []
    for axis in "XY":
        v = None
        for d in root.findall("./Metadata/Scaling/Items/Distance"):
            if d.get("Id") == axis:
                try:
                    v = float(d.findtext("Value") or "")
                except ValueError:
                    v = None
                break
        scale.append(v * 1e6 if v is not None and v > 0 else 1.0)
    return scale[0], scale[1]


def metadata_xml(path: Path, c: czifile.CziFile) -> bytes:
    """The file's metadata XML, the bytes after its segment's header."""
    m = c.metadata_segment
    if not c.header.metadata_position or m is None or not m.xml_size:
        return b""
    at_ = c.header.metadata_position + 32 + 256
    return path.read_bytes()[at_:at_ + m.xml_size]


def covered(out, array: str, doc: dict, plane: dict[str, int]) -> np.ndarray:
    """Where the plane `plane` of an image's level has chunks: [y, x] booleans."""
    axes = doc["dimension_names"]
    mask = np.zeros(doc["shape"][-2:], bool)
    for key in out.refs:
        if key.startswith(f"{array}/c/"):
            start, shape = chunk_place(doc, list(map(int, key[len(array) + 3:].split("/"))))
            if all(start[axes.index(a)] == v for a, v in plane.items() if a in axes):
                mask[start[-2]:start[-2] + shape[-2], start[-1]:start[-1] + shape[-1]] = True
    return mask


def libczi_composite(reader: Any, roi: tuple[int, int, int, int], plane: dict[str, int], pixel_type: str,
                     scene: int | None) -> np.ndarray | None:
    """libCZI's composite of a scene's plane over `roi`; None where libCZI's build has no decoder of
    its subblocks (it builds without a JPEG decoder, its jxrlib reads neither 24bppRGB nor
    32bppBGRA, and on Windows it reads JPEG XR by WIC, which it does not read every pixel type of)."""
    try:
        return np.asarray(reader.read(roi=roi, plane=plane, pixel_type=pixel_type, scene=scene))
    except Exception as e:
        if any(said in str(e) for said in ("not implemented", "Unsupported pixel format",
                                           "need to look into these formats")):
            return None
        raise


@pytest.mark.skipif(pyczi is None, reason="pylibCZIrw is not installed")
@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_full_resolution_levels_are_libczis_composites(path, tmp_path):
    """Of a file of scenes alone (libCZI composites a plane over every series but the scene) whose
    XML ElementTree parses: each image's full-resolution level of a pixel type libCZI composites,
    at each of its first 12 planes, is libCZI's composite of the image's scene and plane over the
    level's extent, where the level has chunks (libCZI fills the rest with 0). A level of B, G, R
    hi-lo subblocks is not compared: pylibCZIrw 6.1.0 on arm64 unpacks only the first 16 bytes of
    each row of one, where czifile agrees with the output."""
    assert pyczi is not None
    out, root, _ = zarrified(path, tmp_path, "czi")
    with czifile.CziFile(path) as c:
        scale = xml_scale(metadata_xml(path, c))
        held, _, _ = placed(out, c)
        if scale is None or any(set(e.dims) & set("BHIRV") for e in c.subblock_directory):
            return
    px, py = scale
    least: dict[str, dict[str, int]] = {}  # of each image, its plane at index 0
    for p in held:
        if not p.array.startswith("tiles/"):
            doc = json.loads(out.bytes_entries[f"{p.array}/zarr.json"])
            axes, samples = doc["dimension_names"], TYPES[int(p.entry.pixel_type)][1]
            index = dict(zip(axes, chunk_place(doc, p.keys[0])[0], strict=True))
            starts = dict(zip(p.entry.dims, p.entry.start, strict=True))
            least.setdefault(p.array.split("/")[0], {
                a: starts.get(a.upper(), 0) - index.get(a, 0) // (samples if a == "c" else 1) for a in "tcz"})
    with pyczi.open_czi(str(path)) as doc_:
        for key in sorted(k for k in out.bytes_entries if re.fullmatch(r"[0-9]+/[0-9]+/zarr\.json", k)):
            k, level = key.split("/")[:2]
            d = json.loads(out.bytes_entries[key])
            group = json.loads(out.bytes_entries[f"{k}/zarr.json"])["attributes"]
            transforms = group["ome"]["multiscales"][0]["datasets"][int(level)]["coordinateTransformations"]
            axes = d["dimension_names"]
            factor = transforms[0]["scale"][axes.index("x")] / px
            dims = group.get("refkv_zarrified", {}).get("czi", {}).get("dimensions", {})
            g = d["chunk_grid"]["configuration"]
            samples = (g.get("chunk_shape") or g["chunk_shapes"])[axes.index("c")] if "c" in axes else 1
            pixel_type = LIBCZI.get((d["data_type"], samples))
            if abs(factor - 1) > 1e-9 or set(dims) - {"S"} or pixel_type is None or (
                    samples > 1 and any(c["name"] == "numcodecs.shuffle" for c in d["codecs"])):
                continue
            array = root.get_array(f"{k}/{level}")
            x0 = round(transforms[1]["translation"][axes.index("x")] / px)
            y0 = round(transforms[1]["translation"][axes.index("y")] / py)
            h, w = d["shape"][-2:]
            lo = least.get(k, {"t": 0, "c": 0, "z": 0})
            extent = [d["shape"][axes.index(a)] // (samples if a == "c" else 1) if a in axes else 1 for a in "tcz"]
            for t, ch, z in list(np.ndindex(*extent))[:12]:
                ours = ndarray(array[tuple({"t": t, "c": slice(ch * samples, (ch + 1) * samples) if samples > 1 else ch,
                                            "z": z}.get(a, slice(None)) for a in axes)])
                plane = {"T": t + lo["t"], "C": ch + lo["c"], "Z": z + lo["z"]}
                theirs = libczi_composite(doc_, (x0, y0, w, h), plane, pixel_type, dims.get("S"))
                if theirs is None:
                    break
                if samples > 1:
                    ours = np.moveaxis(ours, 0, -1)  # samples last, as libCZI gives them, in B, G, R order:
                    if any(c["name"] in ("imagecodecs_jpeg", "imagecodecs_jpegxr") for c in d["codecs"]):
                        ours = ours[..., ::-1]  # JPEG and JPEG XR decode to R, G, B
                elif theirs.ndim == 3:
                    theirs = theirs[..., 0]
                mask = covered(out, f"{k}/{level}", d, {"t": t, "c": ch * samples, "z": z})
                assert ours.shape == theirs.shape, (key, plane)
                np.testing.assert_array_equal(ours[mask], theirs[mask], err_msg=f"{key} {plane}")
