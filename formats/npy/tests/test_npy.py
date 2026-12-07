"""The NumPy IR: the Rust parser and its schema, the projection (formats/npy/spec.md) against
`np.load`'s reading of every synthetic `.npy` file and `.npz` archive, the references to the file,
the members an archive does not present, and the edge chunks it copies. NumPy has no frozen
Python reference: `np.load` is the independent reader."""

import io
import json
import struct
import zipfile
import zlib

import numpy as np
import paths
import pytest
from ir_helpers import zarrified as shared_zarrified

from refkv import _core, build, zarrify
from refkv._narrow import mapping, ndarray, sequence, string
from refkv.errors import BudgetExceeded

ACCEPTED = sorted(p for p in paths.of("npy").fixtures.iterdir() if "reject" not in p.name)


def zarrified(path, tmp_path, chunking=None):
    return shared_zarrified(path, tmp_path, "npy", chunking=chunking)


def as_stored(a: np.ndarray) -> np.ndarray:
    """`np.load`'s array as the layout presents it (formats/npy/spec.md §3
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#3-data-types>): fixed-length
    bytes and voids as `uint8` with a trailing axis of their size."""
    if a.dtype.kind in "SV" and not a.dtype.names:
        n = a.dtype.itemsize
        return np.frombuffer(np.ascontiguousarray(a).tobytes(), dtype=np.uint8).reshape((*a.shape, n))
    return a


def assert_same(got: np.ndarray, want: np.ndarray, where: str) -> None:
    """Equal values, shape and type (a structure's field by field), whatever their byte order."""
    assert got.shape == want.shape, where
    if want.dtype.names:
        assert got.dtype.names == want.dtype.names, where
        for name in want.dtype.names:
            assert_same(got[name], want[name], f"{where}.{name}")
        return
    assert got.dtype.newbyteorder("=") == want.dtype.newbyteorder("="), where
    np.testing.assert_array_equal(got, want, err_msg=where)


# np.load warns of a header Python 2 wrote (npy_python2_long.npy), which it reads all the same
@pytest.mark.filterwarnings("ignore:Reading `.npy` or `.npz` file required additional header parsing")
@pytest.mark.parametrize("path", ACCEPTED, ids=[p.name for p in ACCEPTED])
def test_matches_numpy(path, tmp_path):
    """Every presented array is `np.load`'s, in its shape, type and values, and the output
    references the file whole (zarrified checks it)."""
    _, root, _ = zarrified(path, tmp_path)
    meta = mapping(mapping(root.attrs["refkv_zarrified"])["npy"])
    if path.suffix == ".npy":
        assert meta["kind"] == "npy"
        assert_same(ndarray(root.get_array("array")[...]), as_stored(np.load(path)), path.name)
        return
    assert meta["kind"] == "npz"
    members = [mapping(m) for m in sequence(meta["members"])]
    paths = [string(m["path"]) for m in members if "path" in m]
    assert paths, path.name
    with np.load(path, allow_pickle=False) as loaded:
        for p in paths:
            assert_same(ndarray(root.get_array(p)[...]), as_stored(loaded[p]), f"{path.name}:{p}")
    assert sorted(root.array_keys()) == sorted(paths), path.name


def test_writes_the_root_and_array_documents(tmp_path):
    """The example of formats/npy/spec.md §6
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#6-example>, and its Fortran
    order twin's codecs and chunk."""
    out, _, _ = zarrified(paths.of("npy").fixtures / "npy_c_float64.npy", tmp_path)
    attributes = json.loads(out.bytes_entries["zarr.json"])["attributes"]
    assert list(attributes) == ["zarr_conventions", "refkv_zarrified"]
    assert attributes["refkv_zarrified"]["npy"] == {
        "kind": "npy",
        "array": {"version": [1, 0], "descr": "<f8", "fortran_order": False, "shape": [3, 4], "offset": 128},
    }
    array = json.loads(out.bytes_entries["array/zarr.json"])
    assert array == {
        "zarr_format": 3,
        "node_type": "array",
        "shape": [3, 4],
        "data_type": "float64",
        "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [3, 4]}},
        "chunk_key_encoding": {"name": "default", "configuration": {"separator": "/"}},
        "fill_value": 0,
        "codecs": [{"name": "bytes", "configuration": {"endian": "little"}}],
        "dimension_names": ["dim_0", "dim_1"],
        "attributes": {},
    }
    assert out.refs["array/c/0/0"] == [(128, 96)]
    out, _, _ = zarrified(paths.of("npy").fixtures / "npy_f_float64.npy", tmp_path)
    codecs = json.loads(out.bytes_entries["array/zarr.json"])["codecs"]
    assert codecs[0] == {"name": "transpose", "configuration": {"order": [1, 0]}}


def test_cuts_the_stored_shape(tmp_path):
    """The chunk shapes of conventions §7
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#7-source-values-as-arrays> on
    the stored shape (a Fortran order array's reversed, a trailing axis last), and the chunk key
    of rank 0."""
    cases = {
        "npy_chunk_rows": ([1024, 1100], [512, 1100], 2),
        "npy_chunk_edge": ([523, 2049], [262, 2049], 2),
        "npy_chunk_fortran": ([1000, 1050], [1000, 525], 2),
        "npy_f_int16_3d": ([2, 3, 4], [2, 3, 4], 1),
        "npy_f_bytes": ([3, 2, 2], [3, 2, 2], 1),
        "npy_scalar_int32": ([], [], 1),
        "npy_empty": ([0, 3], [1, 3], 0),
    }
    for name, (shape, chunk_shape, chunks) in cases.items():
        out, _, _ = zarrified(paths.of("npy").fixtures / f"{name}.npy", tmp_path)
        (a,) = [mapping(x) for x in sequence(out.summary["arrays"])]
        assert (a["shape"], a["chunkShape"], a["chunks"]) == (shape, chunk_shape, chunks), name
    out, _, _ = zarrified(paths.of("npy").fixtures / "npy_scalar_int32.npy", tmp_path)
    assert "array/c" in out.refs
    out, _, _ = zarrified(paths.of("npy").fixtures / "npy_f_bytes.npy", tmp_path)
    codecs = json.loads(out.bytes_entries["array/zarr.json"])["codecs"]
    assert codecs[0] == {"name": "transpose", "configuration": {"order": [1, 0, 2]}}


def test_records_the_members_it_does_not_present(tmp_path):
    """An archive's members, presented or not, each with its reason (formats/npy/spec.md §4.2
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#42-an-npz-archive>)."""
    out, _, _ = zarrified(paths.of("npy").fixtures / "npz_mixed.npz", tmp_path)
    members = json.loads(out.bytes_entries["zarr.json"])["attributes"]["refkv_zarrified"]["npy"]["members"]
    got = {m["name"]: m.get("path", m.get("reason")) for m in members}
    assert got == {
        "kept.npy": "kept",
        "deflated.npy": "deflated",
        "bzip2.npy": "method",
        "deflated_trailing.npy": "size",
        "deflated_broken.npy": "header",
        "notes.txt": "not_npy",
        "dir/nested.npy": "name",
        "refkv_source.npy": "reserved",
        "objects.npy": "datatype",
        "long_double.npy": "datatype",
        "short.npy": "size",
        "broken.npy": "header",
        "scalar.npy": "scalar",
        "empty.npy": "empty",
    }
    headed = {m["name"] for m in members if "header" in m}
    assert headed == {
        "kept.npy",
        "deflated.npy",
        "deflated_trailing.npy",
        "objects.npy",
        "long_double.npy",
        "short.npy",
        "scalar.npy",
        "empty.npy",
    }
    assert out.summary["unpresented"] == {
        "datatype": 2,
        "header": 2,
        "method": 1,
        "name": 1,
        "not_npy": 1,
        "reserved": 1,
        "size": 2,
    }


def test_only_refkvs_output_leaves_out_a_member_at_refkv_source(tmp_path):
    """The parser reads a member `refkv_source.npy` as any other, and refkv's output leaves it out
    (formats/npy/spec.md §8.6 <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#86-the-description>),
    whether its array can be presented or not."""
    f = io.BytesIO()
    np.save(f, np.arange(3))
    whole = f.getvalue()
    for name, held, method, read_as in (
        ("stored", whole, zipfile.ZIP_STORED, "refkv_source"),
        ("deflated", whole, zipfile.ZIP_DEFLATED, "refkv_source"),
        ("broken", b"no array", zipfile.ZIP_STORED, "header"),
        ("bzip2", whole, zipfile.ZIP_BZIP2, "method"),
    ):
        path = tmp_path / f"{name}.npz"
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("refkv_source.npy", held, method)
            z.writestr("a.npy", whole)
        with build.read(str(path)) as parsed:
            described = mapping(parsed.description)
        by_name = {m["name"]: m for m in map(mapping, sequence(mapping(described["own"])["members"]))}
        member = by_name["refkv_source.npy"]
        assert member.get("path", member.get("reason")) == read_as, name
        paths_read = [mapping(a)["path"] for a in sequence(described["arrays"])]
        assert paths_read == (["refkv_source", "a"] if read_as == "refkv_source" else ["a"]), name
        out, _, _ = zarrified(path, tmp_path)
        assert [mapping(a)["path"] for a in sequence(out.summary["arrays"])] == ["a"], name
        assert out.summary["unpresented"] == {"reserved": 1}, name
        root = json.loads(out.bytes_entries["zarr.json"])["attributes"]["refkv_zarrified"]["npy"]["members"][0]
        assert {k: root.get(k) for k in ("name", "path", "reason", "header")} == {
            "name": "refkv_source.npy", "path": None, "reason": "reserved", "header": None}, name
        assert "refkv_source/zarr.json" not in out.bytes_entries, name


def test_rejects_an_archive_whose_only_array_is_at_refkv_source(tmp_path):
    """refkv's output rejects it, with the member's reason, and its IR and description can be read."""
    path = tmp_path / "only.npz"
    np.savez(path, refkv_source=np.arange(3))
    with build.read(str(path)) as parsed:
        arrays = sequence(mapping(parsed.description)["arrays"])
        assert [mapping(a)["path"] for a in arrays] == ["refkv_source"]
    with pytest.raises(zarrify.Rejected, match=r"^no member can be presented: refkv_source\.npy \(reserved\)$"):
        zarrify.zarrify(str(path))


NOT_NODE_NAMES = ["__x.npy", "zarr.json.npy", "dir/nested.npy", ".npy", "..npy"]


@pytest.mark.parametrize("name", NOT_NODE_NAMES)
def test_only_refkvs_output_leaves_out_a_member_whose_name_is_no_node_name(tmp_path, name):
    """The parser reads a member whose name without `.npy` is not a Zarr node name as any other, and
    refkv's output leaves it out with the reason `name` and no header (formats/npy/spec.md §8.6
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#86-the-description>)."""
    f = io.BytesIO()
    np.save(f, np.arange(3))
    path = tmp_path / "names.npz"
    with zipfile.ZipFile(path, "w") as z:
        z.writestr(name, f.getvalue())
        z.writestr("a.npy", f.getvalue())
    with build.read(str(path)) as parsed:
        described = mapping(parsed.description)
    assert [mapping(a)["path"] for a in sequence(described["arrays"])] == [name.removesuffix(".npy"), "a"]
    out, _, _ = zarrified(path, tmp_path)
    assert [mapping(a)["path"] for a in sequence(out.summary["arrays"])] == ["a"]
    assert out.summary["unpresented"] == {"name": 1}
    member = json.loads(out.bytes_entries["zarr.json"])["attributes"]["refkv_zarrified"]["npy"]["members"][0]
    assert {k: member.get(k) for k in ("name", "path", "reason", "header")} == {
        "name": name, "path": None, "reason": "name", "header": None}


def test_rejects_an_archive_whose_only_array_has_a_name_that_is_no_node_name(tmp_path):
    """refkv's output rejects it, with the member's reason, and its IR and description can be read."""
    path = tmp_path / "only.npz"
    np.savez(path, __x=np.arange(3))
    with build.read(str(path)) as parsed:
        assert [mapping(a)["path"] for a in sequence(mapping(parsed.description)["arrays"])] == ["__x"]
    with pytest.raises(zarrify.Rejected, match=r"^no member can be presented: __x\.npy \(name\)$"):
        zarrify.zarrify(str(path))


def test_writes_a_deflated_member_as_one_gzip_chunk(tmp_path):
    """A deflated member is one chunk, its deflate stream between a gzip header and a trailer
    of its CRC-32 and size, decoded by `gzip` and then `refkv.skip`, which drops the NPY
    preamble and header (formats/npy/spec.md §8.4
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>)."""
    path = paths.of("npy").fixtures / "npz_compressed.npz"
    out, _, _ = zarrified(path, tmp_path)
    array = json.loads(out.bytes_entries["fortran/zarr.json"])
    assert array["chunk_grid"]["configuration"]["chunk_shape"] == [3, 4, 5]
    assert array["codecs"] == [
        {"name": "transpose", "configuration": {"order": [2, 1, 0]}},
        {"name": "bytes", "configuration": {"endian": "big"}},
        {"name": "refkv.skip", "configuration": {"length": 128}},
        {"name": "gzip", "configuration": {"level": 6}},
    ]
    with zipfile.ZipFile(path) as z:
        info = z.getinfo("fortran.npy")
    o = info.header_offset
    nn, ne = struct.unpack("<HH", path.read_bytes()[o + 26 : o + 30])
    stream = (o + 30 + nn + ne, info.compress_size)
    trailer = struct.pack("<II", info.CRC, info.file_size)
    assert out.refs["fortran/c/0/0/0"] == [bytes.fromhex("1f8b08000000000000ff"), stream, trailer]
    assert [k for k in out.refs if k.startswith("fortran/")] == ["fortran/c/0/0/0"]
    assert "scalar/c" in out.refs
    assert not [k for k in out.refs if k.startswith("empty/")]


def test_edge_chunks_past_the_payload_are_copied(tmp_path):
    """An edge chunk whose reference, with its zero padding, does not fit in a payload is
    copied, padding included (formats/npy/spec.md §8.4
    <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#84-chunks>): with a payload
    limit of 8 bytes, and the array is still `np.load`'s."""
    path = paths.of("npy").fixtures / "npy_chunk_edge.npy"
    out, root, _ = zarrified(path, tmp_path, _core.Chunking(copy_threshold=8))
    assert "array/c/1/0" in out.bytes_entries
    assert "array/c/1/0" not in out.refs
    assert len(out.bytes_entries["array/c/1/0"]) == 262 * 2049
    assert np.array_equal(ndarray(root.get_array("array")[...]), np.load(path))


def test_a_deflated_members_header_is_read_within_its_budget(tmp_path):
    """§8.3 <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>: a deflated
    member whose NPY header ends past byte 2^20 of its stream, past the default
    `npy.max_inflated_header`. At the default the archive is refused, naming the budget; raised, the
    member is presented, its array `np.load`'s."""
    text = "{'descr': '<u2', 'fortran_order': False, 'shape': (3,), }"
    header = (text + " " * ((1 << 20) + 100 - len(text)) + "\n").encode("latin-1")
    npy = b"\x93NUMPY\x02\x00" + struct.pack("<I", len(header)) + header + np.arange(3, dtype="<u2").tobytes()
    path = tmp_path / "h.npz"
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("wide.npy", npy)
    with pytest.raises(BudgetExceeded) as e:
        zarrify.zarrify(str(path))
    assert e.value.limit == "npy.max_inflated_header"
    out = zarrify.zarrify(str(path), limits={"npy.max_inflated_header": 1 << 21})
    assert "wide/zarr.json" in dict(out.mapping)


def raw_zip(members: list[tuple[str, int, bytes, int]]) -> bytes:
    """A ZIP archive of `members`, each its name, method, the bytes it stores and its uncompressed
    size, written as given (CRCs of 0, which the parser does not check)."""
    out, central = b"", b""
    for name, method, data, us in members:
        n = name.encode()
        sizes = (0, len(data), us, len(n))  # the CRC, the sizes and the name's length
        central += struct.pack("<I6H3I5H2I", 0x02014B50, 20, 20, 0, method, 0, 0, *sizes, 0, 0, 0, 0, 0, len(out)) + n
        out += struct.pack("<I5H3I2H", 0x04034B50, 20, 0, method, 0, 0, *sizes, 0) + n + data
    count = len(members)
    return out + central + struct.pack("<IHHHHIIH", 0x06054B50, 0, 0, count, count, len(central), len(out), 0)


def test_a_deflated_member_that_ends_before_its_long_header_is_not_presented(tmp_path):
    """§8.3 <https://github.com/d-v-b/refkv/blob/main/formats/npy/spec.md#83-the-archive>: a deflated
    member whose preamble declares a header past the default `npy.max_inflated_header` but whose
    deflate data ends 100 bytes into its stream, beside a stored member. The stream ends before the
    budget, so the member is not presented (`header`) and the archive is read, not refused."""
    head = b"\x93NUMPY\x02\x00" + struct.pack("<I", 1 << 21) + b"{'descr': '<u2', " + b" " * 70
    short = zlib.compressobj(wbits=-15)
    stream = short.compress(head[:100]) + short.flush(zlib.Z_SYNC_FLUSH)
    ok = io.BytesIO()
    np.save(ok, np.arange(3, dtype="<u2"))
    path = tmp_path / "t.npz"
    path.write_bytes(raw_zip([("wide.npy", 8, stream, 1 << 22), ("ok.npy", 0, ok.getvalue(), len(ok.getvalue()))]))
    keys = dict(zarrify.zarrify(str(path)).mapping)
    assert "ok/zarr.json" in keys
    assert "wide/zarr.json" not in keys
