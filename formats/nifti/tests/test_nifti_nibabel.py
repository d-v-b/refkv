"""Every accepted NIfTI fixture, zarrified and read back through zarr-python, against nibabel, the
reference reader: the array (formats/nifti/spec.md §4.1
<https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>) is nibabel's unscaled
values, its (x, y, z, t, dimension 5) axes in the order (t, c, z, y, x), a color type's samples the
channel axis; and the root's source metadata (§5.1
<https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#51-the-root>) records the scaling
nibabel reads (§4.2 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#42-value-scaling>),
every field of the header as nibabel reads it, and, of a gzipped file (§7.4
<https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>), the extender and
the extensions of the stream, whose chain is read here, apart from nibabel (which fails on some
chains) and from the profile. A file's output references it whole (`ir_helpers.zarrified`); a
pair's, its two files (test_nifti.py's test_a_pair_is_read_as_nibabel_reads_it)."""

import gzip
import io
import math
import struct
from pathlib import Path
from typing import Any

import nibabel as nib
import numpy as np
import paths
import pytest
import zarr
from ir_helpers import zarrified
from nibabel.arrayproxy import ArrayProxy
from nibabel.spatialimages import HeaderDataError
from outputs import zarrified as zarrify_input
from test_nifti_description import assert_header_is_nibabels

import refkv.zarr
from refkv._narrow import at, mapping, ndarray, sequence

FILES = sorted(p for p in paths.of("nifti").fixtures.iterdir()
               if "reject" not in p.name and p.name.lower().endswith((".nii", ".nii.gz", ".hdr")))


def expected(image: Any) -> tuple[np.ndarray, list[str]]:
    """nibabel's raw values as a (t, c, z, y, x) array, without the axes the image does not have,
    and those it has."""
    n = int(image.header["dim"][0])
    data = np.asarray(image.dataobj.get_unscaled())
    color = data.dtype.names is not None
    # the samples, on a last axis
    data = np.stack([data[name] for name in data.dtype.names], axis=-1) if color else data[..., np.newaxis]
    sizes = list(data.shape[:-1]) + [1] * (7 - data.ndim + 1)
    data = data.reshape([*sizes[:5], data.shape[-1]])  # x, y, z, t, dimension 5, samples
    # a color type's samples are the channel axis, and dimension 5 is otherwise
    data = data[..., 0, :] if color else data[..., 0]
    axes = (["t"] if n >= 4 else []) + (["c"] if n >= 5 or color else []) + (["z"] if n >= 3 else []) + ["y", "x"]
    full = data.transpose(3, 4, 2, 1, 0)  # t, c, z, y, x
    return full.squeeze(axis=tuple(i for i, a in enumerate("tczyx") if a not in axes)), axes


def file_bytes(path: Path) -> bytes:
    """The NIfTI file's bytes, a gzipped file's inflated."""
    data = path.read_bytes()
    return gzip.decompress(data) if path.name.endswith(".gz") else data


def raw_header(data: bytes) -> Any:
    """nibabel's reading of the header alone, without the extensions (nibabel's header classes are
    not annotated)."""
    kind: Any = nib.Nifti2Header if data[4:7] in (b"n+2", b"ni2") else nib.Nifti1Header
    return kind.from_fileobj(io.BytesIO(data[:kind.sizeof_hdr] + bytes(4)), check=False)


def load(path: Path, tmp_path: Path) -> Any:
    """nibabel's image. nibabel refuses a valid scl_slope with a scl_inter that is no finite number,
    which the profile (as nifti1_io) takes as 0, and fails on some extension chains (an esize below 8)
    that the profile reads up to where they stop: such a file is loaded from a copy with scl_inter 0
    and the extender's first byte 0."""
    try:
        return nib.load(path)
    except HeaderDataError as e:
        if "invalid intercept" not in str(e) and "extension" not in str(e):
            raise
    except ValueError as e:  # nibabel's error of an esize below 8
        if "read length" not in str(e):
            raise
    data = file_bytes(path)
    header = raw_header(data)
    if not math.isfinite(float(header["scl_inter"])):
        header["scl_inter"] = 0
    copy = tmp_path / path.name.removesuffix(".gz")
    block = header.binaryblock
    copy.write_bytes(block + b"\0" + data[len(block) + 1:])
    return nib.load(copy)


def chain(data: bytes, header: Any) -> tuple[list[int], list[tuple[int, int]]]:
    """The extender's bytes and each extension's (ecode, esize), read from the file's bytes up to
    the voxels, where an esize below 8 or past them ends the chain (§7.1
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#71-header>)."""
    length, order = header.structarr.itemsize, header.endianness
    vox_offset = int(header.structarr["vox_offset"])
    extender, extensions, q = data[length:length + 4], [], length + 4
    if extender[0]:
        while q + 8 <= vox_offset:
            esize, ecode = struct.unpack_from(order + "ii", data, q)
            if esize < 8 or q + esize > vox_offset:
                break
            extensions.append((ecode, esize))
            q += esize
    return list(extender), extensions


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_a_file_reads_back_as_nibabel_reads_it(path, tmp_path):
    """The array's axes, data type and values are nibabel's raw values; the root records nibabel's
    scaling (none of a color type, which NIfTI does not scale, though nibabel keeps its scl_slope),
    the header's version, byte order and every field as nibabel reads them, and a gzip stream's
    extender and extensions as the stream holds them."""
    if path.suffix.lower() == ".hdr":  # a pair, read as a store
        _, out = zarrify_input(str(path))
        root = zarr.open_group(refkv.zarr.store(out.to_store()), mode="r", zarr_format=3)
    else:
        _, root, _ = zarrified(path, tmp_path, "nifti")
    image = load(path, tmp_path)
    want, axes = expected(image)
    array = root.get_array("0")
    got = ndarray(array[...])
    metadata: Any = array.metadata.to_dict()  # JSON, of the shape formats/nifti/spec.md gives
    assert list(metadata["dimension_names"]) == axes
    assert got.dtype == want.dtype.newbyteorder("=")
    assert got.shape == want.shape
    assert np.array_equal(got, want, equal_nan=got.dtype.kind == "f")

    own = mapping(at(root.attrs, "refkv_zarrified", "nifti"))
    proxy = image.dataobj
    assert isinstance(proxy, ArrayProxy)  # (nib.load reads lazily)
    slope, inter = proxy.slope, proxy.inter  # the header's are reset on load
    scaled = image.get_data_dtype().names is None and (slope, inter) != (1, 0)
    assert own.get("scaling") == ({"slope": slope, "inter": inter} if scaled else None)

    data = file_bytes(path)
    header = raw_header(data)
    assert (own["nifti_version"], own["byte_order"]) == (
        2 if isinstance(header, nib.Nifti2Header) else 1, "little" if header.endianness == "<" else "big")
    assert_header_is_nibabels(mapping(own["header"]), header)
    if path.name.endswith(".gz"):
        extender, extensions = chain(data, header)
        stream = mapping(own["gzip"])
        assert stream["extender"] == extender
        assert [(at(e, "ecode"), at(e, "esize")) for e in sequence(stream["extensions"])] == extensions
