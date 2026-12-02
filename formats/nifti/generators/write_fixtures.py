"""Writes synthetic NIfTI files to formats/nifti/fixtures/, covering the rules of
the NIfTI profile (formats/nifti/spec.md §7
<https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#7-nifti-profile>): NIfTI-1 and
NIfTI-2 in both byte orders, 1 to 7 dimensions, every data type, color, units, value scaling,
representable and oblique affines, extensions, chunking, and the inputs the
profile rejects (`nifti_reject_*`).

Most files are packed field by field here, so that every header value is
exactly what the case needs; a few are written by nibabel, as real files are.
formats/nifti/tests/test_nifti_nibabel.py compares each accepted file's
zarrification with nibabel's reading of it.

Usage: uv run python formats/nifti/generators/write_fixtures.py
"""

from __future__ import annotations

import gzip
import math
import struct
import sys
from pathlib import Path

import nibabel as nib
import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

OUT = paths.of("nifti").fixtures

# Offset and struct format of the header fields (formats/nifti/spec.md §2
# <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#2-the-header>).
LAYOUTS = {
    1: {
        "magic": (344, "4s"), "dim": (40, "8h"), "datatype": (70, "h"), "bitpix": (72, "h"),
        "pixdim": (76, "8f"), "vox_offset": (108, "f"), "scl_slope": (112, "f"), "scl_inter": (116, "f"),
        "xyzt_units": (123, "B"), "cal_max": (124, "f"), "cal_min": (128, "f"), "qform_code": (252, "h"),
        "sform_code": (254, "h"), "quatern": (256, "3f"), "qoffset": (268, "3f"), "srow": (280, "12f"),
    },
    2: {
        "magic": (4, "8s"), "dim": (16, "8q"), "datatype": (12, "h"), "bitpix": (14, "h"),
        "pixdim": (104, "8d"), "vox_offset": (168, "q"), "scl_slope": (176, "d"), "scl_inter": (184, "d"),
        "xyzt_units": (500, "i"), "cal_max": (192, "d"), "cal_min": (200, "d"), "qform_code": (344, "i"),
        "sform_code": (348, "i"), "quatern": (352, "3d"), "qoffset": (376, "3d"), "srow": (400, "12d"),
    },
}
LENGTHS = {1: 348, 2: 540}  # the header's bytes, by version
MAGIC = {1: b"n+1\0", 2: b"n+2\0\r\n\x1a\n"}
# datatype: (numpy type, bitpix)
TYPES = {
    2: ("u1", 8), 4: ("i2", 16), 8: ("i4", 32), 16: ("f4", 32), 64: ("f8", 64), 256: ("i1", 8),
    512: ("u2", 16), 768: ("u4", 32), 1024: ("i8", 64), 1280: ("u8", 64), 128: ("u1", 24), 2304: ("u1", 32),
    32: ("c8", 64), 1792: ("c16", 128),
}
AXIS_ALIGNED = [2.0, 0, 0, -10.5, 0, 3.0, 0, 20.25, 0, 0, 4.0, 7.0]


def voxels(shape, datatype: int, order: str, seed: int) -> bytes:
    """Distinct values for every voxel, x fastest, in the file's byte order."""
    np_type, bitpix = TYPES[datatype]
    samples = bitpix // 8 if datatype in (128, 2304) else 1
    count = math.prod(shape) * samples
    values = (np.arange(count, dtype=np.int64) * 7 + seed) % 251 - (0 if np_type[0] == "u" else 100)
    if np_type[0] == "c":  # a real and an imaginary part that differ, so that swapping them shows
        return (values + 0.5j * (values + 1)).astype(order + np_type).tobytes()
    return np.asarray(values).astype(order + np_type).tobytes()


def nifti(name: str, dims, datatype: int = 2, *, version: int = 1, order: str = "<", bitpix: int | None = None,
          vox_offset: float | None = None, data: bytes | None = None, truncate: int = 0, extension: bytes = b"",
          seed: int = 0, **fields) -> None:
    """Packs a single-file NIfTI: header, extender (and extensions), then the voxels."""
    layout = LAYOUTS[version]
    length = LENGTHS[version]
    header = bytearray(length)
    values = {
        "magic": MAGIC[version], "dim": list(dims) + [1] * (8 - len(dims)), "datatype": datatype,
        "bitpix": TYPES.get(datatype, ("u1", 8))[1] if bitpix is None else bitpix,
        "pixdim": [1.0] * 8, "scl_slope": 1.0, "scl_inter": 0.0, "xyzt_units": 2, "cal_max": 0.0, "cal_min": 0.0,
        "qform_code": 0, "sform_code": 0, "quatern": [0.0] * 3, "qoffset": [0.0] * 3, "srow": [0.0] * 12,
    }
    values.update(fields)
    ext = b""
    if extension:
        # One extension: esize (a multiple of 16), ecode 6 (comment), then the text.
        esize = 8 + len(extension) + (-(8 + len(extension)) % 16)
        ext = struct.pack(order + "ii", esize, 6) + extension.ljust(esize - 8, b"\0")
    values["vox_offset"] = length + 4 + len(ext) if vox_offset is None else vox_offset
    struct.pack_into(order + "i", header, 0, length)
    for key, value in values.items():
        offset, fmt = layout[key]
        struct.pack_into(order + fmt, header, offset, *(value if isinstance(value, list) else [value]))
    if data is None:
        n = values["dim"][0]
        data = voxels(values["dim"][1 : n + 1] if 1 <= n <= 7 else [1], datatype if datatype in TYPES else 2,
                      order, seed)
    extender = bytes([1 if ext else 0, 0, 0, 0])
    body = bytes(header) + extender + ext
    body = body.ljust(int(values["vox_offset"]) if math.isfinite(values["vox_offset"]) else len(body), b"\0")
    content = body + data
    (OUT / f"{name}.nii").write_bytes(content[: len(content) - truncate])


def pair(name: str, dims, datatype: int = 2, *, version: int = 1, stem_case=str.lower, prefix: bytes = b"",
         bare: bool = False, short: int = 0, image: bool = True, **fields) -> None:
    """A header-and-image pair (formats/nifti/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#75-header-and-image-pairs>): `nifti`'s file with
    the pair's magic, split into its header file and its image file, `prefix` before the voxels; `bare`: with no
    extender, as a header file may end at its header."""
    n = dims[0]
    size = math.prod(dims[1 : n + 1]) * TYPES[datatype][1] // 8
    fields.setdefault("vox_offset", len(prefix))
    nifti(name, dims, datatype, version=version, magic={1: b"ni1\0", 2: b"ni2\0\r\n\x1a\n"}[version], **fields)
    path = OUT / f"{name}.nii"
    content = path.read_bytes()
    path.unlink()
    head, voxels = content[: len(content) - size], content[len(content) - size :]
    (OUT / f"{name}.{stem_case('hdr')}").write_bytes(head[: LENGTHS[version]] if bare else head)
    if image:
        whole = prefix + voxels
        (OUT / f"{name}.{stem_case('img')}").write_bytes(whole[: len(whole) - short])


def pairs() -> None:
    """Header-and-image pairs: NIfTI-1 and NIfTI-2, in both byte orders; a header file that ends at its header, one
    with extensions, in upper case, and an image file whose voxels do not start it; an edge chunk the
    projection pads; and the inputs the profile rejects."""
    pair("nifti_pair_n1_le_int16", [3, 5, 4, 3], 4, pixdim=[1, 2.0, 3.0, 4.0, 1, 1, 1, 1], sform_code=2,
         srow=AXIS_ALIGNED)
    pair("nifti_pair_n1_be_bare", [4, 4, 3, 2, 2], 4, order=">", bare=True, scl_slope=0.5, scl_inter=-20.0)
    pair("nifti_pair_n2_le_ext_5d", [5, 3, 2, 2, 2, 3], 16, version=2, extension=b"a comment in the header file")
    pair("nifti_pair_n2_be_rgb24", [3, 3, 2, 2], 128, version=2, order=">")
    pair("nifti_pair_n1_le_offset", [3, 3, 2, 2], 512, prefix=bytes(range(16)))
    pair("nifti_pair_n1_le_complex64", [3, 4, 3, 2], 32)
    pair("nifti_pair_upper", [3, 3, 2, 2], 2, stem_case=str.upper)
    pair("nifti_pair_edge_chunk", [2, 65537, 2], 2, version=2)
    rng = np.random.default_rng(2)
    nib.Nifti1Pair(rng.integers(0, 255, (6, 5, 4), dtype=np.uint8), np.diag([0.5, 0.75, 1.25, 1.0])).to_filename(
        OUT / "nifti_pair_nibabel.img")
    pair("nifti_reject_pair_no_image", [3, 3, 2, 2], 2, image=False)
    pair("nifti_reject_pair_image_short", [3, 3, 2, 2], 4, short=1)
    pair("nifti_reject_pair_vox_negative", [3, 3, 2, 2], 2, vox_offset=-16.0)


def member(data: bytes, name: bytes = b"") -> bytes:
    """`data` as one gzip member, of no time, with the original file's name when given (as gzip
    writes one), its OS byte at 255, "unknown": zlib writes its build's OS code there, so that
    fixtures would differ between platforms."""
    plain = gzip.compress(data, compresslevel=6, mtime=0)
    if not name:
        return plain[:9] + b"\xff" + plain[10:]
    return plain[:3] + b"\x08" + plain[4:9] + b"\xff" + name + b"\0" + plain[10:]


def gzipped(name: str, dims, datatype: int = 2, *, stream=None, wrap=member, **fields) -> None:
    """A NIfTI file gzipped whole, `<name>.nii.gz`: `nifti`'s file, through `stream` when given
    (what the gzip stream holds, of the file's bytes), then `wrap`."""
    nifti(name, dims, datatype, **fields)
    path = OUT / f"{name}.nii"
    content = path.read_bytes()
    path.unlink()
    (OUT / f"{name}.nii.gz").write_bytes(wrap(stream(content) if stream else content))


def gzip_files() -> None:
    """Files gzipped whole (formats/nifti/spec.md §7.4
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>): with the
    original file's name in the member, as gzip writes one; a chain of extensions; a transposed
    array in a padded file; and the streams a chunk cannot decode."""
    gzipped("nifti_gzip_n1_le_int16_named", [3, 5, 4, 3], 4, pixdim=[1, 2.0, 3.0, 4.0, 1, 1, 1, 1],
            sform_code=2, srow=AXIS_ALIGNED, wrap=lambda b: member(b, b"t1w.nii"))
    gzipped("nifti_gzip_n1_be_ext", [4, 4, 3, 2, 2], 4, order=">", extension=b"a comment in the stream",
            scl_slope=0.5, scl_inter=-20.0, cal_min=-30.0, cal_max=10.0)
    gzipped("nifti_gzip_n2_le_5d_padded", [5, 3, 2, 2, 2, 3], 16, version=2, vox_offset=1024, cal_min=0.0, cal_max=9.0)
    gzipped("nifti_gzip_n2_be_rgb24", [3, 3, 2, 2], 128, version=2, order=">")
    gzipped("nifti_gzip_n1_le_complex64", [3, 4, 3, 2], 32)
    gzipped("nifti_reject_gzip_trailing", [3, 3, 2, 2], 2, stream=lambda b: b + b"TRAILER!")
    gzipped("nifti_reject_gzip_members", [3, 3, 2, 2], 2, wrap=lambda b: member(b[:400]) + member(b[400:]))
    gzipped("nifti_reject_gzip_header_cut", [3, 3, 2, 2], 2, stream=lambda b: b[:350])


def quaternion_b(radians: float) -> list[float]:
    """A rotation about x: quatern_b, c, d."""
    return [math.sin(radians / 2), 0.0, 0.0]


def by_nibabel() -> None:
    """Files as nibabel writes them."""
    rng = np.random.default_rng(1)
    affine = np.diag([0.5, 0.75, 1.25, 1.0])
    affine[:3, 3] = [-12.0, 3.5, 40.0]
    img = nib.Nifti1Image(rng.integers(0, 255, (6, 5, 4), dtype=np.uint8), affine)
    img.header.set_xyzt_units("mm")
    img.to_filename(OUT / "nifti_nibabel_n1_uint8.nii")
    # NIfTI-2, 5D (a vector per voxel, as in displacement fields), with a comment extension.
    data = rng.standard_normal((5, 4, 3, 2, 3)).astype(np.float32)
    img = nib.Nifti2Image(data, np.diag([2.0, 2.0, 2.0, 1.0]))
    img.header.set_xyzt_units("micron", "msec")
    img.header["pixdim"][4] = 250
    img.header.extensions.append(nib.nifti1.Nifti1Extension("comment", b"written by write_fixtures.py"))
    img.to_filename(OUT / "nifti_nibabel_n2_vector_ext.nii")
    # RGB24, which nibabel stores from a structured array.
    rgb = np.zeros((4, 3, 2), dtype=[("R", "u1"), ("G", "u1"), ("B", "u1")])
    for c in "RGB":
        rgb[c] = rng.integers(0, 255, rgb.shape)
    nib.Nifti1Image(rgb, np.eye(4)).to_filename(OUT / "nifti_nibabel_rgb24.nii")


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for p in [*OUT.glob("*.nii"), *OUT.glob("*.nii.gz"), *OUT.glob("*.hdr"), *OUT.glob("*.HDR"), *OUT.glob("*.img"),
              *OUT.glob("*.IMG")]:
        p.unlink()
    by_nibabel()

    # NIfTI-1 and NIfTI-2, both byte orders, 3D/4D/5D, units, affines, scaling.
    nifti("nifti_n1_le_int16_3d_sform", [3, 5, 4, 3], 4, pixdim=[1, 2.0, 3.0, 4.0, 1, 1, 1, 1],
          sform_code=2, srow=AXIS_ALIGNED, qform_code=1, quatern=quaternion_b(0.3))
    nifti("nifti_n1_be_int16_4d_scaled", [4, 4, 3, 2, 5], 4, order=">", xyzt_units=2 | 8,
          pixdim=[-1, 1.5, 1.5, 3.0, 2.5, 1, 1, 1], scl_slope=0.5, scl_inter=-20.0, cal_min=-30.0, cal_max=10.0,
          sform_code=1, srow=[-1.5, 0, 0, 90, 0, 1.5, 0, -126, 0, 0, 3, -72])
    nifti("nifti_n1_le_qform_identity", [3, 4, 3, 2], 512, xyzt_units=3, pixdim=[1, 0.25, 0.5, 2.0, 1, 1, 1, 1],
          qform_code=1, qoffset=[100.0, -50.5, 0.125])
    nifti("nifti_n1_be_qform_oblique", [3, 4, 3, 2], 512, order=">", qform_code=1, quatern=quaternion_b(0.1),
          qoffset=[1.0, 2.0, 3.0], pixdim=[1, 1.1, 1.2, 1.3, 1, 1, 1, 1])
    nifti("nifti_n1_le_qfac_negative", [3, 4, 3, 2], 2, qform_code=1, qoffset=[1.0, 2.0, 3.0],
          pixdim=[-1, 1, 1, 1, 1, 1, 1, 1])
    nifti("nifti_n2_le_float32_4d", [4, 3, 4, 2, 3], 16, version=2, xyzt_units=2 | 16,
          pixdim=[1, 0.9, 0.9, 1.1, 750.0, 1, 1, 1], sform_code=4, srow=AXIS_ALIGNED, cal_min=0.0, cal_max=200.0)
    nifti("nifti_n2_be_float64_5d", [5, 3, 2, 2, 2, 3], 64, version=2, order=">", xyzt_units=1 | 24,
          pixdim=[1, 0.001, 0.001, 0.002, 0.5, 1, 1, 1], cal_min=-5.0, cal_max=5.0)
    nifti("nifti_n2_be_rgba32", [3, 3, 2, 2], 2304, version=2, order=">")
    nifti("nifti_n1_be_rgb24_4d", [4, 2, 3, 2, 2], 128, order=">", cal_min=0.0, cal_max=100.0, scl_slope=3.0)
    nifti("nifti_n1_le_rgba32_2d", [2, 3, 2], 2304, extension=b"an extension before the voxels")
    # Complex: both widths, both byte orders; a display range, which a complex type does not use.
    nifti("nifti_n1_le_complex64", [3, 4, 3, 2], 32, xyzt_units=2, cal_min=-5.0, cal_max=5.0)
    nifti("nifti_n1_be_complex64_4d", [4, 3, 2, 2, 3], 32, order=">", scl_slope=2.0, scl_inter=1.0)
    nifti("nifti_n2_le_complex128_5d", [5, 2, 2, 2, 2, 2], 1792, version=2)
    nifti("nifti_n2_be_complex128", [3, 4, 3, 2], 1792, version=2, order=">")

    # Every other data type.
    for datatype, name in [(256, "int8"), (8, "int32"), (768, "uint32"), (1024, "int64"), (1280, "uint64"),
                           (64, "float64")]:
        nifti(f"nifti_dtype_{name}", [3, 3, 2, 2], datatype, seed=datatype)
    for datatype, name in [(512, "uint16"), (16, "float32"), (4, "int16")]:
        nifti(f"nifti_dtype_{name}_be", [3, 3, 2, 2], datatype, order=">", seed=datatype)

    # Dimensions.
    nifti("nifti_dims_1d", [1, 7], 2)
    nifti("nifti_dims_2d", [2, 5, 3], 4)
    nifti("nifti_dims_4d_t1", [4, 3, 2, 2, 1], 2)
    nifti("nifti_dims_7d_ones", [7, 3, 2, 2, 2, 2, 1, 1], 2)
    nifti("nifti_dims_unread_beyond_n", [3, 3, 2, 2, 0, -5, 9, 9], 2)

    # Header values that change the output but are never rejected.
    nan, inf = float("nan"), float("inf")
    nifti("nifti_edge_pixdim_invalid", [4, 3, 2, 2, 2], 2, xyzt_units=2 | 8, pixdim=[1, nan, -2.0, 0.0, inf, 1, 1, 1])
    nifti("nifti_edge_units_unknown", [4, 3, 2, 2, 2], 2, xyzt_units=5 | 32, pixdim=[1, 2, 2, 2, 2, 1, 1, 1])
    nifti("nifti_edge_n2_units_negative", [4, 3, 2, 2, 2], 2, version=2, xyzt_units=-1)
    nifti("nifti_edge_slope_zero", [3, 3, 2, 2], 4, scl_slope=0.0, scl_inter=5.0, cal_min=1.0, cal_max=2.0)
    nifti("nifti_edge_slope_nan", [3, 3, 2, 2], 4, scl_slope=nan, scl_inter=5.0)
    nifti("nifti_edge_inter_inf", [3, 3, 2, 2], 4, scl_slope=2.0, scl_inter=inf, cal_min=-4.0, cal_max=8.0)
    nifti("nifti_edge_slope_negative", [3, 3, 2, 2], 4, scl_slope=-2.0, scl_inter=1.0, cal_min=-4.0, cal_max=8.0)
    nifti("nifti_edge_slope_trivial", [3, 3, 2, 2], 4, scl_slope=1.0, scl_inter=0.0)
    nifti("nifti_edge_cal_reversed", [3, 3, 2, 2], 4, cal_min=8.0, cal_max=-4.0)
    nifti("nifti_edge_sform_set_not_representable", [3, 3, 2, 2], 2, sform_code=1,
          srow=[1, 0.01, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0], qform_code=1, qoffset=[5.0, 6.0, 7.0])
    nifti("nifti_edge_sform_nan", [3, 3, 2, 2], 2, sform_code=1, srow=[1, 0, 0, nan, 0, 1, 0, 0, 0, 0, 1, 0])
    nifti("nifti_edge_sform_code_negative", [3, 3, 2, 2], 2, sform_code=-1, srow=AXIS_ALIGNED,
          qform_code=2, qoffset=[1.5, 2.5, 3.5])
    nifti("nifti_edge_qform_2d", [2, 4, 3], 2, qform_code=1, qoffset=[1.0, 2.0, 3.0])
    nifti("nifti_edge_vox_offset_padded", [3, 3, 2, 2], 4, vox_offset=480.0)

    # Row blocks: slices of 140000 bytes split into 2 blocks of 350 rows.
    nifti("nifti_rowblock_split", [3, 200, 700, 1], 2)

    # Rejected, one per rule of formats/nifti/spec.md §7.1
    # <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#71-header> (and the profile
    # choice of §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>).
    nifti("nifti_reject_dim0", [0, 3, 2, 2], 2)
    nifti("nifti_reject_dim0_8", [8, 3, 2, 2, 1, 1, 1, 1], 2, data=b"\0" * 12)
    nifti("nifti_reject_dim_zero", [3, 3, 0, 2], 2, data=b"\0" * 12)
    nifti("nifti_reject_dim_negative", [3, 3, -2, 2], 2, data=b"\0" * 12)
    nifti("nifti_reject_n2_dim_huge", [3, 2**53, 1, 1], 2, version=2, data=b"\0" * 12)
    nifti("nifti_reject_dim6", [6, 3, 2, 1, 1, 1, 2], 2)
    nifti("nifti_reject_dim7", [7, 3, 2, 1, 1, 1, 1, 2], 2)
    nifti("nifti_reject_complex256", [3, 3, 2, 2], 2048, bitpix=256, data=b"\0" * 384)
    nifti("nifti_reject_float128", [3, 3, 2, 2], 1536, bitpix=128, data=b"\0" * 192)
    nifti("nifti_reject_binary", [3, 8, 2, 2], 1, bitpix=1, data=b"\0" * 4)
    nifti("nifti_reject_datatype_unknown", [3, 3, 2, 2], 3, bitpix=8, data=b"\0" * 12)
    nifti("nifti_reject_bitpix", [3, 3, 2, 2], 4, bitpix=8)
    nifti("nifti_reject_rgb_5d", [5, 3, 2, 1, 1, 2], 128)
    nifti("nifti_reject_vox_offset_fraction", [3, 3, 2, 2], 2, vox_offset=352.5)
    nifti("nifti_reject_vox_offset_nan", [3, 3, 2, 2], 2, vox_offset=float("nan"))
    nifti("nifti_reject_vox_offset_zero", [3, 3, 2, 2], 2, vox_offset=0.0)
    nifti("nifti_reject_vox_offset_in_extender", [3, 3, 2, 2], 2, vox_offset=348.0)
    nifti("nifti_reject_n2_vox_offset_low", [3, 3, 2, 2], 2, version=2, vox_offset=540)
    nifti("nifti_reject_truncated", [3, 3, 2, 2], 4, truncate=1)
    nifti("nifti_reject_n2_size_overflow", [3, 2**30, 2**30, 2**30], 2, version=2, data=b"\0" * 12)
    nifti("nifti_reject_n2_short_header", [3, 3, 2, 2], 2, version=2, data=b"", truncate=540 + 4 - 100)
    nifti("nifti_reject_pair_magic", [3, 3, 2, 2], 2, magic=b"ni1\0")


def reconstruction() -> None:
    """A comment (text), a 100-byte DICOM extension (an array), a chain cut short
    (the rest as bytes) and bytes after the voxels (formats/nifti/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>)."""
    nifti("nifti_reconstruction", [3, 4, 3, 2], 2, extension=b"hello", vox_offset=496.0)
    path = OUT / "nifti_reconstruction.nii"
    content = bytearray(path.read_bytes())
    dicom = struct.pack("<ii", 112, 2) + bytes(range(104))  # esize 112, ecode 2
    cut = struct.pack("<ii", 4, 0) + bytes(8)  # esize 4: the chain stops here
    content[368:496] = dicom + cut
    path.write_bytes(bytes(content) + b"TRAILER!")


def patched(name: str, region: bytes, dims=(3, 4, 3, 2), datatype: int = 2, header: dict | None = None,
            **fields) -> None:
    """A NIfTI-1 file whose bytes from the extender (348) to the voxels are `region`,
    and whose header has the bytes of `header` (offset: bytes) as given."""
    nifti(name, list(dims), datatype, vox_offset=348.0 + len(region), **fields)
    path = OUT / f"{name}.nii"
    content = bytearray(path.read_bytes())
    content[348:348 + len(region)] = region
    for offset, value in (header or {}).items():
        content[offset:offset + len(value)] = value
    path.write_bytes(bytes(content))


def ext(ecode: int, data: bytes, esize: int | None = None) -> bytes:
    """One extension, its data padded with NULs to a multiple of 16 bytes."""
    esize = 8 + len(data) + (-(8 + len(data)) % 16) if esize is None else esize
    return struct.pack("<ii", esize, ecode) + data.ljust(esize - 8, b"\0")


def blocks_and_regions() -> None:
    """Slices split into rows, rows split along x, the bytes between the header and the voxels,
    the extensions' budget, char fields with bytes after their NUL, and a window that
    overflows (formats/nifti/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>, §4.4
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#44-channels>, §5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>)."""
    # A row of 160000 bytes: 2 chunks of 1 row and 10000 voxels.
    nifti("nifti_block_x_split", [2, 20000, 1], 64, order=">")
    # RGBA32, slices of 132000 bytes: 2 chunks of 110 rows.
    nifti("nifti_block_rows_edge_rgba", [2, 150, 220], 2304)
    # NIfTI-2 RGB24, a row of 135000 bytes: chunks of 22500 voxels, transposed.
    nifti("nifti_block_x_split_rgb24", [3, 45000, 1, 2], 128, version=2)
    # The extender's first byte is 0, and bytes that are not padding follow it.
    patched("nifti_region_no_extender", bytes(4) + b"not padding, not an extension".ljust(44, b"\0"))
    # Reserved extender bytes, one extension.
    patched("nifti_region_extender_reserved", b"\1\7\x08\x09" + ext(6, b"hello"))
    # A chain, then 4 bytes, too few for an extension.
    patched("nifti_region_chain_tail", b"\1\0\0\0" + ext(6, b"abcdefg") + b"XYZW")
    # A chain, then 16 zero bytes: padding.
    patched("nifti_region_chain_zero_pad", b"\1\0\0\0" + ext(6, b"abcdefg") + bytes(16))
    # 400 small binary extensions: over the root's budget, so on refkv_source.
    patched("nifti_region_extensions_moved",
            b"\1\0\0\0" + b"".join(ext(40, struct.pack("<4i", i, -i, 3 * i, 7)) for i in range(400)))
    # A comment of 70000 bytes, over the limit of a text value, and one of 64 KiB, at it.
    patched("nifti_region_text_large", b"\1\0\0\0" + ext(6, b"<" + b"x" * 69998 + b">")
            + ext(6, b"y" * 65536, 65536 + 8))
    # descrip, aux_file and intent_name with bytes after their first NUL.
    patched("nifti_header_rest", bytes(4), header={
        148: b"visible\0hidden after the NUL", 228: b"aux\0\0\0more", 328: b"\0x"})
    # (cal_max - scl_inter) / scl_slope overflows binary64: the window is omitted. (NIfTI-1's
    # binary32 values cannot overflow it.)
    nifti("nifti_edge_n2_window_overflow", [3, 3, 2, 2], 4, version=2, scl_slope=1.0, scl_inter=-1.7e308,
          cal_min=0.0, cal_max=1.7e308)


def chunks_and_extensions() -> None:
    """Chunks that hold many slices, a fifth dimension stored before the fourth, more
    channels than get display windows, and extensions over the root's budget
    (formats/nifti/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>, §4.4
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#44-channels>, §5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>)."""
    # 40000 float32 values of one voxel: 2 chunks of 20000 values along t.
    nifti("nifti_chunk_time_series", [4, 1, 1, 1, 40000], 16, version=2)
    # 100 channels of 3 time points of a 2 x 2 slice: one chunk across c and t, transposed,
    # and, with over 64 channels, no display windows.
    nifti("nifti_chunk_many_channels", [5, 2, 2, 1, 3, 100], 4, version=2, order=">", cal_min=0.0, cal_max=100.0)
    # A row of 131073 bytes: 2 chunks of 65537 voxels, the second padded with a zero byte (a range of the
    # zero data source).
    nifti("nifti_chunk_edge_literal", [1, 131073], 2, version=2)
    # Over the budget: a binary extension, a long comment and 900 short ones. The long comment
    # and the first short ones fit on the root as text; the others' data is a family.
    patched("nifti_region_extensions_compact", b"\1\0\0\0" + ext(2, bytes(range(100))) + ext(6, b"z" * 9000)
            + b"".join(ext(6, b"comment %d" % i) for i in range(900)))
    # A description that is not UTF-8: an ISO 8859-1 text value.
    patched("nifti_header_latin1", bytes(4), header={148: b"caf\xe9"})


def exact_bytes() -> None:
    """Text extensions whose esize is not the fewest NULs' (one shorter than that, one
    longer), on the root and over its budget, and float header fields whose bits a JSON
    number or "NaN" does not keep: negative zeros and NaNs other than the canonical one
    (formats/nifti/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>)."""
    patched("nifti_region_text_esize", b"\1\0\0\0" + ext(6, b"abc", 32) + ext(6, b"hello", 13) + ext(4, b"<x/>")
            + ext(6, b"12345678") + bytes(3))
    patched("nifti_region_extensions_compact_esize",
            b"\1\0\0\0" + b"".join(ext(6, b"note %d" % i, 48) for i in range(700)))
    f32 = lambda bits: struct.pack("<I", bits)  # noqa: E731
    patched("nifti_header_float_bits", bytes(4), header={
        56: f32(0x80000000),  # intent_p1: -0.0
        96: f32(0x80000000),  # pixdim[5]: -0.0
        112: f32(0x7FA00000),  # scl_slope: a signaling NaN (no scaling)
        128: f32(0x7FC00000),  # cal_min: the canonical NaN, "NaN"
        132: f32(0xFFC00000),  # slice_duration: a negative NaN
        136: f32(0x7FC00001),  # toffset: a NaN with a payload
        284: f32(0x80000000),  # srow_x[1]: -0.0
    })
    nifti("nifti_header_n2_float_bits", [3, 3, 2, 2], 2, version=2, order=">")
    path = OUT / "nifti_header_n2_float_bits.nii"
    content = bytearray(path.read_bytes())
    f64 = lambda bits: struct.pack(">Q", bits)  # noqa: E731
    for offset, value in {80: f64(1 << 63), 200: f64(0x7FF8000000000000), 208: f64(0xFFF8000000000000),
                          216: f64(0x7FF8000000000001), 112: f64(0x7FF4000000000000)}.items():
        content[offset:offset + 8] = value  # intent_p1, cal_min, slice_duration, toffset, pixdim[1]
    path.write_bytes(bytes(content))


def packed_extensions() -> None:
    """Chains kept as packed columns (formats/nifti/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#5-source-metadata>): over the
    budget once
    built (760 empty comments), over it by their count alone (2500, of which the first that
    fit are on the root as text), and a family whose data is cut in 2 chunks, the second
    holding over a payload's worth of ranges (so its bytes are copied), with members inlined
    as text and members of no bytes."""
    patched("nifti_region_extensions_built_over", b"\1\0\0\0" + ext(6, b"") * 760)
    patched("nifti_region_extensions_count_over", b"\1\0\0\0" + ext(6, b"") * 2500)
    chain = []
    for i in range(24000):
        if i % 1000 == 500:
            chain.append(ext(6, b"note %d" % i))
        elif i % 1000 == 700:
            chain.append(struct.pack("<ii", 8, 0))
        elif i == 2000:
            chain.append(ext(0, bytes(range(256)) * 4100))
        else:
            chain.append(struct.pack("<ii", 17, 0) + bytes([i % 251]) * 9)
    patched("nifti_region_extensions_family_chunks", b"\1\0\0\0" + b"".join(chain))


if __name__ == "__main__":
    main()
    pairs()
    gzip_files()
    reconstruction()
    blocks_and_regions()
    chunks_and_extensions()
    exact_bytes()
    packed_extensions()
