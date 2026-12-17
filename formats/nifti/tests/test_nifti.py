"""The NIfTI IR: the Rust parser and its schema, the image projection against the frozen
profile (revision 25), the references to the file, and hostile probes (huge extension counts,
an esize past the voxel data, a negative esize, dimensions past the file)."""

import gzip
import json
import os
import struct
import time
from pathlib import Path
from typing import Any

import nibabel as nib
import numpy as np
import paths
import pytest
import zarr
from ir_helpers import (
    REVISED,
    as_the_reference,
    assert_references_the_file,
    same_hierarchy,
    unreferenced,
    zarrified,
)
from outputs import built_in, ir_of
from outputs import zarrified as zarrify_input
from refkv_reference import _legacy_common, virtualize  # the frozen reference (ir_helpers)

import refkv.zarr
from refkv import _core
from refkv._narrow import at, integer
from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.zarrify import Rejected, zarrify

NIIS = sorted(paths.of("nifti").fixtures.glob("*.nii"))


@pytest.mark.parametrize("path", [p for p in NIIS if p.name not in REVISED], ids=lambda p: p.name)
def test_projects_as_the_reference(path, tmp_path):
    as_the_reference(path, tmp_path, "nifti")


@pytest.mark.parametrize(("name", "data_type", "endian", "axes"), [
    ("nifti_n1_le_complex64", "complex64", "little", (2, 1, 0)),
    ("nifti_n1_be_complex64_4d", "complex64", "big", (3, 2, 1, 0)),
    ("nifti_n2_le_complex128_5d", "complex128", "little", (3, 4, 2, 1, 0)),
    ("nifti_n2_be_complex128", "complex128", "big", (2, 1, 0)),
])
def test_complex_voxels_are_complex_arrays(name, data_type, endian, axes, tmp_path):
    """COMPLEX64 and COMPLEX128 (formats/nifti/spec.md §3
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#3-data-types>) are read back as
    nibabel reads them, in either byte order, with no display window."""
    path = paths.of("nifti").fixtures / f"{name}.nii"
    _, root, _ = zarrified(path, tmp_path, "nifti")
    array = root["0"]
    assert isinstance(array, zarr.Array)
    metadata: Any = array.metadata.to_dict()  # JSON, of the shape formats/nifti/spec.md gives
    assert metadata["data_type"] == data_type
    assert tuple(metadata["fill_value"]) == (0.0, 0.0)
    assert metadata["codecs"][-1]["configuration"]["endian"] == endian
    image: Any = nib.load(path)  # nibabel's own annotations stop at the base class
    expected = np.asarray(image.dataobj.get_unscaled()).transpose(axes)
    assert expected.imag.any()
    assert np.array_equal(np.asarray(array[...]), expected)
    ome: Any = root.attrs["ome"]
    assert "omero" not in ome


def test_edge_chunks_past_the_payload_are_copied_as_the_reference_copies_them(tmp_path, monkeypatch):
    """An edge chunk whose reference (its range and its zero padding) does not fit in a
    payload is copied into the archive, padding included (formats/nifti/spec.md §7.2
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#72-chunks>). With
    NIfTI's chunk limit no file reaches it in practice, so both sides take a payload limit
    of 8 bytes here: every padded edge chunk is copied, by the run's last batch, and the
    hierarchy is the frozen reference's."""
    monkeypatch.setattr(_legacy_common, "MAX_PAYLOAD", 8)
    copied = 0
    for path in NIIS:
        url = f"https://data.test/{path.name}"
        try:
            _, ref = virtualize(str(path), url)
        except Rejected:
            continue
        _, out = built_in(str(path), url, chunking=_core.Chunking(copy_threshold=8))
        same_hierarchy(ref, out)  # the copied chunks' bytes included
        copied += sum(k.startswith("0/c/") for k in out.bytes_entries)
        data = path.read_bytes()
        assert_references_the_file(out, data, tmp_path)
    assert copied >= 1  # nifti_chunk_edge_literal.nii's edge chunk


def nifti1(chain: bytes, vox: int, voxels: bytes = bytes(8), dims=(1, 8)) -> bytes:
    """A little-endian NIfTI-1 uint8 file: the header, the extender 1, `chain` up to `vox`
    (zero-padded), then the voxels."""
    h = bytearray(348)
    struct.pack_into("<i", h, 0, 348)
    dim = list(dims) + [1] * (8 - len(dims))
    struct.pack_into("<8h", h, 40, *dim)
    struct.pack_into("<hh", h, 70, 2, 8)
    struct.pack_into("<f", h, 108, float(vox))
    struct.pack_into("<f", h, 112, 1.0)
    h[344:348] = b"n+1\0"
    body = bytes(h) + b"\1\0\0\0" + chain
    return body + bytes(vox - len(body)) + voxels


def probe(tmp_path, data: bytes):
    """(the output, seconds), or Rejected; the IR is valid and the output references the file whole."""
    path = tmp_path / "p.nii"
    path.write_bytes(data)
    t = time.perf_counter()
    _, out = built_in(str(path), "https://data.test/p.nii")
    ir = ir_of(out)
    seconds = time.perf_counter() - t
    ir.check()
    assert_references_the_file(out, data, tmp_path, "p.vzip")
    return out, seconds


def test_a_million_empty_extensions_are_described_and_folded(tmp_path):
    """2^20 extensions of 8 bytes (the least): one element each, parsed in seconds."""
    n = 1 << 20
    chain = struct.pack("<ii", 8, 6) * n
    out, seconds = probe(tmp_path, nifti1(chain, 352 + 8 * n))
    assert integer(out.summary["elements"]) >= n
    assert seconds < 30


def test_an_esize_past_the_voxels_or_negative_ends_the_chain(tmp_path):
    """The chain stops at an esize that reaches past the voxel data, or below 8: the rest
    are gaps, never read as extensions."""
    for bad in (1 << 30, -16, 7):
        chain = struct.pack("<ii", 16, 6) + b"abcdefgh" + struct.pack("<ii", bad, 6)
        out, _ = probe(tmp_path, nifti1(chain, 400))
        assert out.summary["extensions"] is True


def test_integers_past_2_53_are_exact_in_the_root(tmp_path):
    """NIfTI-2 i64 fields the profile never checks (slice_start, slice_end, and dim[4..7]
    beyond n): every integer is an exact JSON integer in the root (i64::MIN included), where the
    reference writes one past +-(2^53 - 1) as text (spec/conventions.md §6
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>)."""
    edges = [2**53 - 1, -(2**53 - 1), 2**53, -(2**53), 2**63 - 1]
    h = bytearray(540)
    struct.pack_into("<i", h, 0, 540)
    h[4:12] = b"n+2\0\r\n\x1a\n"
    struct.pack_into("<hh", h, 12, 2, 8)
    struct.pack_into("<8q", h, 16, 3, 2, 2, 2, *edges[:3], -(1 << 63))
    struct.pack_into("<q", h, 168, 544)
    struct.pack_into("<qq", h, 224, edges[3], edges[4])
    path = tmp_path / "m.nii"
    path.write_bytes(bytes(h) + bytes(4) + bytes(8))
    _, out = built_in(str(path), "https://data.test/m.nii")
    header = json.loads(out.bytes_entries["zarr.json"])["attributes"]["refkv_zarrified"]["nifti"]["header"]
    assert header["dim"][4:] == [2**53 - 1, -(2**53 - 1), 2**53, -(1 << 63)]
    assert (header["slice_start"], header["slice_end"]) == (-(2**53), 2**63 - 1)
    _, ref = virtualize(str(path), "https://data.test/m.nii")
    same_hierarchy(ref, out)


def test_dimensions_past_the_file_are_rejected(tmp_path):
    """Huge dimensions whose voxel data the file does not hold: rejected, not read."""
    path = tmp_path / "d.nii"
    path.write_bytes(nifti1(b"", 352, dims=(3, 32767, 32767, 32767)))
    with pytest.raises(Rejected, match="voxel data at 352 is outside"):
        built_in(str(path), "https://data.test/d.nii")


def test_a_large_extension_is_not_read(tmp_path):
    """One 64 MiB extension: described by its 8-byte head, its data never read."""
    big = 64 << 20
    chain = struct.pack("<ii", big, 4) + bytes(big - 8)
    data = nifti1(chain, 352 + big)
    path = tmp_path / "l.nii"
    path.write_bytes(data)
    _, out = built_in(str(path), "https://data.test/l.nii")
    assert integer(at(out.summary, "planner", "asked")) < 1 << 21


@pytest.mark.skipif(os.environ.get("REFKV_LARGE_TESTS") != "1",
                    reason="a 16 GiB sparse file, 5 GB of memory and about 13 minutes: set REFKV_LARGE_TESTS=1")
def test_more_than_2_22_chunks_are_cut_as_the_reference_cuts_them(tmp_path):
    """A NIfTI-2 uint8 volume of 4096 x 43 x 97542 voxels (a sparse file of 16 GiB): its
    rows of 43 x 4096 bytes do not fit the chunk limit with a small padding, so the cut
    moves to x, and the array has 97542 x 43 = 4194306 chunks of one row, more than 2^22
    (formats/nifti/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#41-the-array>). The IR
    cuts them all, as the frozen reference does: the archives are equivalent outside
    refkv_source."""
    import compare  # noqa: PLC0415 (it edits sys.path)

    x, y, z = 4096, 43, 97542
    h = bytearray(540)
    struct.pack_into("<i", h, 0, 540)
    h[4:12] = b"n+2\0\r\n\x1a\n"
    struct.pack_into("<hh", h, 12, 2, 8)
    struct.pack_into("<8q", h, 16, 3, x, y, z, 1, 1, 1, 1)
    struct.pack_into("<q", h, 168, 544)
    path = tmp_path / "big.nii"
    with open(path, "wb") as f:
        f.write(bytes(h) + bytes(4))
        f.truncate(544 + x * y * z)
    url = "https://data.test/big.nii"
    _, ref = virtualize(str(path), url)
    ref.write(str(tmp_path / "ref.vzip"))
    del ref
    _, out = built_in(str(path), url)
    assert out.summary["chunks"] == z * y > 1 << 22
    out.to_store().save_vzip(str(tmp_path / "ir.vzip"))
    del out
    a = compare._zip_view(tmp_path / "ref.vzip")
    b = compare._zip_view(tmp_path / "ir.vzip")
    assert compare.differences(compare.without_source(compare.at_revision(a)), compare.without_source(b)) == []


PAIRS = sorted(p for p in paths.of("nifti").fixtures.iterdir()
               if "nifti_pair_" in p.name and p.suffix in (".hdr", ".HDR"))


@pytest.mark.parametrize("header", PAIRS, ids=lambda p: p.name)
def test_a_pair_is_read_as_nibabel_reads_it(header, monkeypatch):
    """A header-and-image pair (formats/nifti/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#75-header-and-image-pairs>), found by its
    magic and read as a store: its array is nibabel's, with its edge chunks copied or not; its root names the
    image file, and its chunks are ranges of that file. The header file, which no chunk references, is
    referenced whole under `refkv_source/objects/`."""
    image_name = header.name[:-4] + {".hdr": ".img", ".HDR": ".IMG"}[header.suffix]
    monkeypatch.setattr(_legacy_common, "MAX_PAYLOAD", 8)
    copied_fmt, copied_out = via_named(header, _core.Chunking(copy_threshold=8))
    monkeypatch.undo()
    fmt, out = via_named(header)
    assert fmt == copied_fmt == "nifti"
    assert out.store
    root = zarr.open_group(refkv.zarr.store(out.to_store()), mode="r", zarr_format=3)
    copied_root = zarr.open_group(refkv.zarr.store(copied_out.to_store()), mode="r", zarr_format=3)
    array = root.get_array("0")
    attrs: Any = dict(root.attrs)
    assert attrs["refkv_zarrified"]["nifti"]["data_file"] == image_name
    assert attrs["refkv_zarrified"]["source"]["url"].endswith(header.name)
    image: Any = nib.load(header)
    assert image.header["magic"].item() in (b"ni1", b"ni2")
    want = np.asarray(image.dataobj.get_unscaled())
    got = np.asarray(array[...])
    assert np.array_equal(np.sort(got, axis=None), np.sort(pair_values(want), axis=None))
    assert np.array_equal(got, np.asarray(copied_root.get_array("0")[...]))
    assert out.sizes == {k: (header.parent / k).stat().st_size for k in (header.name, image_name)}
    assert unreferenced(out) == []
    assert out.refs[f"refkv_source/objects/{header.name}"] == [("object", header.name, 0, header.stat().st_size)]


@pytest.mark.parametrize("header", PAIRS, ids=lambda p: p.name)
def test_a_pair_reads_one_file_beside_its_header(header):
    """A pair's header reads one file beside it, its image (the limit `files`, which its budgets'
    exemption counts on): read within `files` of 1 as at the default, and refused at 0."""
    assert via_named(header)[1].refs == zarrify_input(str(header), limits={"files": 1})[1].refs
    with pytest.raises(BudgetExceeded) as e:
        zarrify_input(str(header), limits={"files": 0})
    assert e.value.limit == "files"


def pair_values(array: np.ndarray) -> np.ndarray:
    """nibabel's values as a plain array: the samples of a color type, each as a value."""
    if array.dtype.names is None:
        return array
    return np.stack([array[name] for name in array.dtype.names], axis=-1)


def via_named(path: Path, chunking: _core.Chunking | None = None) -> tuple[str, Any]:
    return zarrify_input(str(path), chunking=chunking)


def test_a_gzipped_files_chain_is_read_within_its_budget(tmp_path):
    """§7.4 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>: a gzipped
    file whose extension chain takes 1.5 MiB, past the default `nifti.gzip_chain`, a comment at its
    end. At the default the input is refused, naming the budget; raised, the chain is read to its end
    and the description holds every extension, the comment's text with it. A chain of exactly the
    budget's bytes, padding after it, is read at the default."""
    big = struct.pack("<ii", 1 << 19, 4) + bytes((1 << 19) - 8)
    comment = struct.pack("<ii", 16, 6) + b"the end\0"
    chain = big * 3 + comment
    path = tmp_path / "c.nii.gz"
    path.write_bytes(gzip.compress(nifti1(chain, 352 + len(chain)), mtime=0))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(path))
    assert e.value.limit == "nifti.gzip_chain"
    for most in (1 << 21, 2**64 - 1):
        with read(path, limits={"nifti.gzip_chain": most}) as parsed:
            extensions = parsed.description["gzip"]["extensions"]
        assert [x["esize"] for x in extensions] == [1 << 19] * 3 + [16], most
        assert extensions[-1]["data"] == "the end", most
    exact = tmp_path / "e.nii.gz"
    exact.write_bytes(gzip.compress(nifti1(big * 2, 352 + 2 * len(big) + 64), mtime=0))
    with read(exact) as parsed:
        assert [x["esize"] for x in parsed.description["gzip"]["extensions"]] == [1 << 19] * 2


def test_a_gzipped_file_whose_stream_ends_inside_its_chain_is_rejected(tmp_path):
    """§7.4 <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#74-gzipped-files>: a gzipped
    file whose first extension declares 3 MiB, past the default `nifti.gzip_chain`, but whose stream
    ends 400 bytes in. The stream is read to where it ends, past no budget, and the file is too
    short: rejected, not refused."""
    path = tmp_path / "t.nii.gz"
    path.write_bytes(gzip.compress(nifti1(struct.pack("<ii", 3 << 20, 4), 4 << 20)[:400], mtime=0))
    with pytest.raises(Rejected) as e:
        zarrify(str(path))
    assert not isinstance(e.value, BudgetExceeded)
