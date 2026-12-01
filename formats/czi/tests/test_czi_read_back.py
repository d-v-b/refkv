"""The CZI fixtures zarrified and read back through zarr-python, against the file as czifile and
pylibCZIrw (ZEISS libCZI) read it: each subblock's chunks against czifile's pixels of the subblock,
and each full-resolution level of a pixel type libCZI composites against libCZI's composite of its
scene and plane (formats/czi/spec.md §4.3
<https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#43-image-arrays> and §4.4
<https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#44-tiles>)."""

import json
import re
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import czifile
import imagecodecs
import numpy as np
import pytest
import zarr
from ir_helpers import zarrified
from test_czi import CZIS
from zarr.core.buffer import default_buffer_prototype
from zarr.core.sync import sync

from refkv._narrow import ndarray

try:
    from pylibCZIrw import czi as pyczi
except ImportError:  # the free-threaded CI job installs no pylibCZIrw (.github/workflows/ci.yml)
    pyczi = None

FILES = [p for p in CZIS if "reject" not in p.name]
# each pixel type's data type and samples
TYPES = {0: ("u1", 1), 1: ("<u2", 1), 2: ("<f4", 1), 3: ("u1", 3), 4: ("<u2", 3), 8: ("<f4", 3), 9: ("u1", 4),
         10: ("<c8", 1), 11: ("<c8", 3), 12: ("<i4", 1), 13: ("<f8", 1)}
# the compressions whose samples of three or four the file stores as B, G, R(, A), which czifile gives as R, G, B
BGR = (0, 5, 6)
# the pixel types libCZI composites, by the level's data type and samples
LIBCZI = {("uint8", 1): "Gray8", ("uint16", 1): "Gray16", ("float32", 1): "Gray32Float", ("uint8", 3): "Bgr24",
          ("uint16", 3): "Bgr48"}
CHUNK = re.compile(r"((?:[0-9]+/[0-9]+)|(?:tiles/[0-9]+))/c/([0-9/]+)")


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


def placed(out, c: czifile.CziFile) -> tuple[list[Placed], set[str]]:
    """Each subblock czifile lists that an array holds, found by where its chunks' first ranges
    start in the file (within the subblock's data, past a Zstd header), and the chunk keys that no
    subblock holds."""
    starts: dict[int, list[tuple[str, list[int]]]] = {}
    for key, parts in out.refs.items():
        m = CHUNK.fullmatch(key)
        if m and parts and isinstance(parts[0], tuple):
            starts.setdefault(parts[0][0], []).append((m[1], list(map(int, m[2].split("/")))))
    held, unheld = [], {k for k in out.refs if CHUNK.fullmatch(k)}
    for e in c.subblock_directory:
        sb = e.read_segment_data(c)
        assert isinstance(sb, czifile.CziSubBlockSegmentData), "a deleted segment"
        hits = [h for o in range(sb.data_offset, sb.data_offset + 4) for h in starts.get(o, [])]
        if not hits:
            continue  # unplaced: its data is referenced in the file alone
        array = hits[0][0]
        keys = sorted(idx for o, hs in starts.items() if sb.data_offset <= o < sb.data_offset + sb.data_size
                      for a, idx in hs if a == array)
        unheld -= {f"{array}/c/" + "/".join(map(str, k)) for k in keys}
        held.append(Placed(e, sb, array, keys))
    return held, unheld


def by_hand(raw: bytes, doc: dict, shape: list[int]) -> np.ndarray:
    """A chunk decoded without zarr-python, as a reader without rectilinear support would read
    it chunk by chunk (formats/czi/spec.md §7.7
    <https://github.com/d-v-b/refkv/blob/main/formats/czi/spec.md#77-reading-the-output>)."""
    names = [c["name"] for c in doc["codecs"]]
    order = next((c["configuration"]["order"] for c in doc["codecs"] if c["name"] == "transpose"), None)
    if "imagecodecs_jpeg" in names:
        a = imagecodecs.jpeg8_decode(raw)
    elif "imagecodecs_jpegxr" in names:
        a = imagecodecs.jpegxr_decode(raw)
    else:
        b = imagecodecs.zstd_decode(raw) if "zstd" in names else raw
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


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_every_subblock_reads_as_czifile_reads_it(path, tmp_path):
    """Each subblock an array holds, read through zarr-python over its chunks, is its chunks
    decoded by hand and is czifile's pixels of it, its samples in the order the file stores them
    (czifile gives an uncompressed or Zstd subblock's B, G, R as R, G, B, and its alpha as 255: the
    alpha is the file's bytes); and every chunk of an image's level or a tile array is a subblock's."""
    out, root, _ = zarrified(path, tmp_path, "czi")
    with czifile.CziFile(path) as c:
        held, unheld = placed(out, c)
        assert not unheld
        for p in held:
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
            want = czifile_pixels(p, got.shape[:2])
            if compression in BGR and samples > 1:
                got = got[..., [2, 1, 0, 3][:samples]]
                if pixel_type == 9:
                    if compression == 0:
                        raw = np.frombuffer(p.segment.data(raw=True), "u1")[3::4][:got[..., 3].size]
                        np.testing.assert_array_equal(got[..., 3], raw.reshape(got.shape[:2]))
                    got, want = got[..., :3], want[..., :3]
            assert got.shape == want.shape, p.array
            np.testing.assert_array_equal(got, want, err_msg=f"{p.array} {p.keys}")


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
    its subblocks (it builds without a JPEG decoder, and its jxrlib reads neither 24bppRGB nor
    32bppBGRA)."""
    try:
        return np.asarray(reader.read(roi=roi, plane=plane, pixel_type=pixel_type, scene=scene))
    except Exception as e:
        if "not implemented" in str(e) or "Unsupported pixel format" in str(e):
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
        held, _ = placed(out, c)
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
