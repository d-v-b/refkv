"""The PNM IR and the image projection (formats/pnm/spec.md) against the readings of netpbmfile and
Pillow, the independent readers, of every synthetic file; the references to the file; and the edge
chunks the projection copies. The inputs the profile rejects are in
formats/pnm/conformance/rejects.json, which python/tests/ir/test_rejects.py reads."""

import io
import json
import re

import netpbmfile
import numpy as np
import paths
import pytest
from ir_helpers import zarrified as shared_zarrified
from PIL import Image

from refkv import _core
from refkv._narrow import mapping, ndarray

FILES = sorted(p for p in paths.of("pnm").fixtures.iterdir() if "reject" not in p.name)
# comments that touch the magic and each number, which netpbmfile does not read, and Pillow reads as the
# Netpbm documents had them until June 2024, with their line ends: it reads the file without them
TOUCHING = "pnm_comments_touching.pgm"
# the files netpbmfile does not read: that one, and those whose header is longer than the 4096 bytes it looks
# for it in
BY_PILLOW = {"pnm_long_comment.pgm", "pnm_header_window.pgm", "pnm_header_limit.pgm", TOUCHING}
# (the batches, the bytes) the parser asks for of a file (a host may read more): the first 64 KiB, unless
FIRST_READ = 1 << 16
READS = {
    "pnm_long_comment.pgm": (2, 70028),  # the header goes on, so twice as many, here the whole file
    "pnm_header_limit.pgm": (5, 1 << 20),  # four times over
    "pnm_trailing_far.pgm": (2, FIRST_READ + 64),  # the first bytes after the raster
}


def by_netpbmfile(path):
    """(magic, the raster's offset, the samples) as netpbmfile reads a file."""
    with netpbmfile.NetpbmFile(path) as f:
        return f.magicnumber, f.dataoffset, f.asarray()


def by_pillow(path):
    """The samples as Pillow reads a file, or None for a file of 2-byte color, which it reduces to 8
    bits."""
    data = path.read_bytes()
    with Image.open(io.BytesIO(re.sub(rb"#[^\r\n]*", b"", data, count=4) if path.name == TOUCHING else data)) as im:
        got = np.asarray(im)
        maxval = 65535 if im.mode.startswith("I") else 255
    if data.startswith(b"P6") and by_netpbmfile(path)[2].dtype != np.uint8:
        return None
    return got.astype(np.uint8 if maxval == 255 else np.uint16)


def zarrified(path, tmp_path, chunking=None):
    """(the output, the hierarchy's root group), cut as `chunking` says; the IR covers the file,
    which the output references whole (ir_helpers.zarrified)."""
    out, root, _ = shared_zarrified(path, tmp_path, "pnm", chunking=chunking)
    return out, root


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_matches_the_readers(path, tmp_path):
    """The array holds the samples netpbmfile and Pillow read, with the channels first, and the
    parser asks for what formats/pnm/spec.md §8.1
    <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#81-the-header> says."""
    want = by_pillow(path)
    if path.name in BY_PILLOW:
        assert want is not None
    else:
        _, _, theirs = by_netpbmfile(path)
        assert want is None or np.array_equal(theirs, want)
        want = theirs
    out, root = zarrified(path, tmp_path)
    got = ndarray(root.get_array("0")[...])
    want = want if want.ndim == 2 else np.moveaxis(want, -1, 0)
    assert (got.dtype, got.shape) == (want.dtype.newbyteorder("="), want.shape)
    assert np.array_equal(got, want)
    assert out.summary["sizes"] == dict(zip("yx" if want.ndim == 2 else "cyx", want.shape, strict=True))
    planner = mapping(out.summary["planner"])
    assert (planner["batches"], planner["asked"]) == READS.get(path.name, (1, min(path.stat().st_size, FIRST_READ)))


GRAY, COLOR = [("C0", "FFFFFF")], [("R", "FF0000"), ("G", "00FF00"), ("B", "0000FF")]
BYTES, BIG = {"name": "bytes"}, {"name": "bytes", "configuration": {"endian": "big"}}
LAST = {"name": "transpose", "configuration": {"order": [1, 2, 0]}}

# fixture: (the root's source metadata, its channels, the array's chunk shape, its codecs, (key, ranges) of a chunk)
CASES = {
    "pnm_p5_uint8.pgm": (("P5", 5, 3, 255, []), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(11, 15)])),
    "pnm_p5_uint16.pgm": (("P5", 5, 3, 65535, []), GRAY, [3, 5], [BIG], ("0/c/0/0", [(13, 30)])),
    "pnm_p6_uint8.ppm": (("P6", 5, 3, 255, []), COLOR, [3, 3, 5], [LAST, BYTES], ("0/c/0/0/0", [(11, 45)])),
    "pnm_p6_uint16.ppm": (("P6", 5, 3, 65535, []), COLOR, [3, 3, 5], [LAST, BIG], ("0/c/0/0/0", [(13, 90)])),
    "pnm_one_pixel.pgm": (("P5", 1, 1, 255, []), GRAY, [1, 1], [BYTES], ("0/c/0/0", [(11, 1)])),
    "pnm_whitespace.pgm": (("P5", 5, 3, 255, []), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(21, 15)])),
    "pnm_comments.ppm": (("P6", 5, 3, 255, [{"latin1": "File written by a program\xa8 4.0"}, " a µm scale", "",
                                           " ends in a CR", " another # mark"]),
                         COLOR, [3, 3, 5], [LAST, BYTES], ("0/c/0/0/0", [(91, 45)])),
    "pnm_comments_touching.pgm": (("P5", 5, 3, 255, ["a", "b", "c", "d"]), GRAY, [3, 5], [BYTES],
                                  ("0/c/0/0", [(19, 15)])),
    "pnm_raster_hash.pgm": (("P5", 4, 1, 255, []), GRAY, [1, 4], [BYTES], ("0/c/0/0", [(11, 4)])),
    "pnm_crlf_raster.pgm": (("P5", 3, 1, 255, []), GRAY, [1, 3], [BYTES], ("0/c/0/0", [(13, 3)])),
    "pnm_long_comment.pgm": (("P5", 5, 3, 255, ["c" * 70000]), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(70013, 15)])),
    "pnm_header_window.pgm": (("P5", 5, 3, 255, ["c" * 65523]), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(65536, 15)])),
    "pnm_header_limit.pgm": (("P5", 5, 3, 255, ["c" * 1048563]), GRAY, [3, 5], [BYTES],
                             ("0/c/0/0", [(1 << 20, 15)])),
    "pnm_trailing_word.pgm": (("P5", 5, 3, 255, []), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(11, 15)])),
    "pnm_trailing_far.pgm": (("P5", 300, 220, 255, []), GRAY, [220, 300], [BYTES], ("0/c/0/0", [(15, 66000)])),
    "pnm_trailing_bytes.pgm": (("P5", 5, 3, 255, []), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(11, 15)])),
    "pnm_trailing_magic_like.pgm": (("P5", 5, 3, 255, []), GRAY, [3, 5], [BYTES], ("0/c/0/0", [(11, 15)])),
    # chunks (formats/pnm/spec.md §4.1
    # <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#41-the-array>): blocks of rows, and
    # an edge chunk padded with zero bytes, of the zero data source
    "pnm_chunk_rows.pgm": (("P5", 1000, 1100, 255, []), GRAY, [550, 1000], [BYTES],
                           ("0/c/1/0", [(17 + 550000, 550000)])),
    "pnm_chunk_color.ppm": (("P6", 500, 400, 65535, []), COLOR, [3, 200, 500], [LAST, BIG],
                            ("0/c/0/1/0", [(17 + 600000, 600000)])),
    "pnm_chunk_edge.pgm": (("P5", 524289, 1, 65535, []), GRAY, [1, 262145], [BIG],
                           ("0/c/0/1", [(18 + 524290, 524288), (1, 0, 2)])),
    "pnm_pillow.pgm": (("P5", 4, 3, 255, []), GRAY, [3, 4], [BYTES], ("0/c/0/0", [(11, 12)])),
    "pnm_pillow.ppm": (("P6", 4, 3, 255, []), COLOR, [3, 3, 4], [LAST, BYTES], ("0/c/0/0/0", [(11, 36)])),
}


def test_zarrifies_the_synthetic_files(tmp_path):
    """Each file's header, channels, chunk shape, codecs and a chunk's reference."""
    assert sorted(CASES) == [p.name for p in FILES]
    for name, (header, channels, chunk_shape, codecs, (key, ranges)) in CASES.items():
        out, _ = zarrified(paths.of("pnm").fixtures / name, tmp_path)
        attributes = json.loads(out.bytes_entries["zarr.json"])["attributes"]
        assert set(attributes) == {"ome", "zarr_conventions", "refkv_zarrified"}, name
        meta = dict(zip(["magic", "width", "height", "maxval", "comments"], header, strict=True))
        assert attributes["refkv_zarrified"]["pnm"] == meta, name
        array = json.loads(out.bytes_entries["0/zarr.json"])
        axes = ["y", "x"] if channels is GRAY else ["c", "y", "x"]
        assert array["dimension_names"] == axes, name
        assert array["chunk_grid"]["configuration"]["chunk_shape"] == chunk_shape, name
        assert array["codecs"] == codecs, name
        assert out.refs[key] == ranges, name
        assert out.data == ({b"\0\0": 1} if name == "pnm_chunk_edge.pgm" else {}), name  # the zero data source
        assert attributes["ome"]["multiscales"] == [{
            "axes": [{"name": a, "type": "channel" if a == "c" else "space"} for a in axes],
            "datasets": [{"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1] * len(axes)}]}],
        }], name
        window = {"min": 0, "max": meta["maxval"], "start": 0, "end": meta["maxval"]}
        assert attributes["ome"]["omero"] == {"channels": [
            {"label": label, "color": color, "active": True, "window": window} for label, color in channels]}, name
        summary = {"magic": meta["magic"], "dataType": array["data_type"], "maxval": meta["maxval"],
                   "chunkShape": chunk_shape, "comments": len(header[-1]),
                   "chunks": sum(k.startswith("0/c/") for k in out.refs)}
        assert {**out.summary, **summary} == out.summary, name


def test_edge_chunks_past_the_payload_are_copied(tmp_path):
    """An edge chunk whose reference (its range and its zero padding) does not fit in a payload is
    copied into the archive, padding included (formats/pnm/spec.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#83-chunks>). With the chunk limit no
    file reaches it in practice, so the core takes a payload limit of 8 bytes here."""
    path = paths.of("pnm").fixtures / "pnm_chunk_edge.pgm"
    out, root = zarrified(path, tmp_path, _core.Chunking(copy_threshold=8))
    assert "0/c/0/1" not in out.refs
    assert out.bytes_entries["0/c/0/1"] == path.read_bytes()[18 + 524290:] + b"\0\0"
    assert np.array_equal(ndarray(root.get_array("0")[...]), by_netpbmfile(path)[2])
