"""The IR's stored arrays (spec/stored-array.md): for every NumPy fixture, the descriptions against
NumPy's own reading of each array's header (a `.npy` file's, and each `.npz` member's, presented
or not), the descriptions' JSON document, valid against spec/stored-array.json, and the chunk map
read through the Arrow PyCapsule interface; the reader's reading of every form of the document,
and one test per form it refuses."""

import ast
import contextlib
import io
import json
import re
import struct
import warnings
import zipfile
from collections.abc import Generator
from dataclasses import replace
from fractions import Fraction
from pathlib import Path
from typing import Any

import h5py
import jsonschema
import numpy as np
import paths
import pydicom
import pytest
import zarr
from astropy.io import fits
from outputs import file_run
from pydicom.pixels.utils import pixel_dtype
from pydicom.uid import ExplicitVRBigEndian
from zarr.codecs import BytesCodec

from refkv._narrow import mapping, sequence
from refkv.build import read as build_read
from refkv.host.planner import open_transport
from refkv.ir import Ir
from refkv.ir.stored import (
    ArrayType,
    BoolType,
    BytesType,
    Codec,
    ComplexType,
    DurationType,
    Each,
    ElementPlace,
    EnumMember,
    EnumType,
    ExtentPlace,
    FloatType,
    Given,
    Grid,
    InstantType,
    IntType,
    Listed,
    Source,
    Sparse,
    Stored,
    StoredArray,
    StoredType,
    StringType,
    StructMember,
    StructType,
    UnitParameter,
    Value,
    read,
    read_type,
)

SCHEMA = json.loads((paths.SPEC / "stored-array.json").read_text())
NPY = sorted(p for p in paths.of("npy").fixtures.iterdir() if "reject" not in p.name)
HDF5 = sorted(p for p in paths.of("hdf5").fixtures.iterdir() if p.suffix in (".h5", ".nwb") and "reject" not in p.name)
FITS = sorted(p for p in paths.of("fits").fixtures.iterdir() if ".fits" in p.name and "reject" not in p.name)
DICOM = sorted(p for p in paths.of("dicom").fixtures.glob("*.dcm") if "reject" not in p.name)
# NumPy warns of a header Python 2 wrote (npy_python2_long.npy), which it reads all the same
PYTHON2 = "ignore:Reading `.npy` or `.npz` file required additional header parsing"

# (shape, fortran_order, item bits: None for an object or a size of 0, the data's offset, NumPy's
# dtype: None where NumPy has none on this machine)
type Header = tuple[tuple[int, ...], bool, int | None, int, np.dtype | None]
# a descr NumPy has no type for on this machine (a long double of 16 bytes where its long double has
# 8): its header is read as text, and its item bits are its size's, which NumPy cannot give here
UNTYPED = {"<f16": 128, "<c32": 256}


def numpy_header(f) -> Header | None:
    """NumPy's reading of the NPY header at `f`'s position, or None where NumPy refuses it. Version
    3 lays its header out as version 2 does, in UTF-8 rather than Latin-1 text: NumPy's public
    readers read versions 1 and 2, so a version 3 header's text is decoded here and its `descr`
    read by NumPy's `descr_to_dtype`."""
    start = f.tell()
    try:
        major, _ = np.lib.format.read_magic(f)
    except ValueError:
        return None
    if major == 3:
        n = struct.unpack("<I", f.read(4))[0]
        h = ast.literal_eval(f.read(n).decode("utf-8"))
        dtype = np.lib.format.descr_to_dtype(h["descr"])
        bits = None if dtype.hasobject or dtype.itemsize == 0 else dtype.itemsize * 8
        return tuple(h["shape"]), bool(h["fortran_order"]), bits, f.tell(), dtype
    reader = np.lib.format.read_array_header_1_0 if major == 1 else np.lib.format.read_array_header_2_0
    try:
        shape, fortran, dtype = reader(f, max_header_size=1 << 30)
    except ValueError:
        f.seek(start + 8)
        n = struct.unpack("<H" if major == 1 else "<I", f.read(2 if major == 1 else 4))[0]
        try:
            h = ast.literal_eval(f.read(n).decode("latin-1"))
        except (ValueError, SyntaxError):
            return None
        if not isinstance(h, dict) or h.get("descr") not in UNTYPED:
            return None
        return tuple(h["shape"]), bool(h["fortran_order"]), UNTYPED[h["descr"]], f.tell(), None
    bits = None if dtype.hasobject or dtype.itemsize == 0 else dtype.itemsize * 8
    return tuple(shape), bool(fortran), bits, f.tell(), dtype


def described(path: Path) -> tuple[Ir, Stored, dict]:
    """The IR of the NumPy file at `path`, its stored arrays (their document checked against the
    schema), and its facts."""
    core, facts, _ = file_run("npy", open_transport(str(path)))
    jsonschema.validate(json.loads(core.stored_arrays()), SCHEMA)
    ir = Ir(core)
    return ir, ir.stored_arrays(), facts


def against_numpy(path: Path, stored: Stored, facts: dict) -> list[tuple[StoredArray, Header]]:
    """Each description with NumPy's reading of its header: a `.npy` file's one, and, of a `.npz`
    archive, each stored or deflated member's whose header the parser read (a member the profile
    does not present included). A deflated member's header is read from what its stream inflates
    to, where its description's elements are: NumPy's offsets are that stream's."""
    by_path = {a.path: a for a in stored.arrays}
    if path.suffix == ".npy":
        with path.open("rb") as f:
            h = numpy_header(f)
        assert h is not None
        assert set(by_path) == {"header"}
        return [(by_path["header"], h)]
    members = [mapping(m) for m in sequence(mapping(facts["own"])["members"])]
    pairs = []
    with zipfile.ZipFile(path) as z, path.open("rb") as f:
        for i, info in enumerate(z.infolist()):
            mine = [a for p, a in by_path.items() if (p or "").startswith(f"entries/{i}/")]
            if info.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED) or "header" not in members[i]:
                assert not mine, info.filename
                continue
            if info.compress_type == zipfile.ZIP_DEFLATED:
                with z.open(info) as member:
                    h = numpy_header(io.BytesIO(member.read()))
            else:
                f.seek(info.header_offset)
                n, e = struct.unpack("<HH", f.read(30)[26:30])
                f.seek(info.header_offset + 30 + n + e)
                h = numpy_header(f)
            assert h is not None, info.filename
            assert [a.path for a in mine] == [f"entries/{i}/data/header"], info.filename
            pairs.append((mine[0], h))
    assert len(pairs) == len(stored.arrays)
    return pairs


@pytest.mark.filterwarnings(PYTHON2)
@pytest.mark.parametrize("path", NPY, ids=[p.name for p in NPY])
def test_npy_arrays_are_described_as_numpy_reads_them(path):
    """Each described array has NumPy's shape (reversed, with `axes`, for a Fortran-order array of
    two or more axes), its dtype's item size (none for an object array), and its header, the one
    declaration, ends where NumPy's data starts."""
    ir, stored, facts = described(path)
    for d, (shape, fortran, bits, offset, _) in against_numpy(path, stored, facts):
        reverse = fortran and len(shape) >= 2
        assert d.shape == (shape[::-1] if reverse else shape), d.path
        assert d.axes == (tuple(range(len(shape)))[::-1] if reverse else None), d.path
        assert d.item_bits == bits, d.path
        assert d.declarations == (ElementPlace(d.element, None, None),), d.path
        start, length = ir.extent(d.element)
        assert start + length == offset, d.path
        assert d.grid is None or d.grid.sparse is None, d.path


@pytest.mark.filterwarnings(PYTHON2)
@pytest.mark.parametrize("path", NPY, ids=[p.name for p in NPY])
def test_npy_chunk_map_crosses_the_capsule_interface(path):
    """The chunk map, as a record batch and as a stream, of the schema spec/stored-array.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#41-the-arrow-schema> gives,
    holds one row for each presented array of data: its unit, an element starting where NumPy's
    data does, as many bytes long as NumPy's array."""
    ir, stored, facts = described(path)
    pa = pytest.importorskip("pyarrow")
    cm = ir.chunk_map()
    batch = pa.record_batch(cm)
    assert batch.equals(pa.RecordBatchReader.from_stream(cm).read_next_batch())
    assert len(cm) == batch.num_rows
    assert batch.schema.metadata == {b"refkv.chunk_map": b"0"}
    assert batch.schema.names == ["array", "coords", "element", "member", "range", "ranges", "chain", "skips"]
    assert batch.schema.field("range").type == pa.struct([
        pa.field("offset", pa.uint64(), nullable=False), pa.field("length", pa.uint64(), nullable=False),
    ])
    assert batch.schema.field("coords").type == pa.large_list(pa.field("item", pa.uint64(), nullable=False))
    assert batch.schema.field("ranges").type == pa.large_list(pa.field("item", pa.struct([
        pa.field("object", pa.dictionary(pa.int32(), pa.utf8())),
        pa.field("offset", pa.uint64(), nullable=False),
        pa.field("length", pa.uint64(), nullable=False),
    ]), nullable=False))
    rows = {r["array"]: r for r in batch.to_pylist()}
    assert len(rows) == batch.num_rows
    units = 0
    for d, (shape, _, bits, offset, _) in against_numpy(path, stored, facts):
        k = stored.arrays.index(d)
        size = (bits or 0) // 8 * int(np.prod(shape, dtype=object))
        if d.grid is None or size == 0:
            assert k not in rows, d.path
            continue
        r = rows[k]
        assert ir.extent(r["element"]) == (offset, size), d.path
        assert r["coords"] == [0] * len(shape), d.path
        assert (r["member"], r["range"], r["ranges"], r["chain"], r["skips"]) == (None,) * 5, d.path
        units += 1
    assert units == batch.num_rows


def numpy_dtype(t: StoredType) -> np.dtype:
    """The NumPy dtype of a stored type, made from the type alone, as any consumer of the IR may: no
    format's code, no header."""
    def order(o: str | None) -> str:
        return {"little": "<", "big": ">", None: "|"}[o]
    match t:
        case IntType(bits, signed, o):
            return np.dtype(f"{order(o)}{'i' if signed else 'u'}{bits // 8}")
        case FloatType(f, o):
            return np.dtype(f"{order(o)}f{ {'binary16': 2, 'binary32': 4, 'binary64': 8}[f]}")
        case BytesType(size):
            return np.dtype(f"V{size}")
        case BoolType():
            return np.dtype("?")
        case EnumType(_, storage):
            return numpy_dtype(storage)
        case ComplexType(ArrayType((2,), FloatType(f, o))):
            return np.dtype(f"{order(o)}c{ {'binary32': 8, 'binary64': 16}[f]}")
        case StringType(None | "ascii" | "utf8", _, BytesType(size)):
            return np.dtype(f"S{size}")
        case StringType("utf32", "null_padded", ArrayType((n,), IntType(32, False, o))):
            return np.dtype(f"{order(o)}U{n}")
        case InstantType(unit, count, IntType(64, True, o)) | DurationType(unit, count, IntType(64, True, o)):
            kind = "M" if isinstance(t, InstantType) else "m"
            return np.dtype(f"{order(o)}{kind}8[{count if count > 1 else ''}{unit}]")
        case ArrayType(shape, of):
            return np.dtype((numpy_dtype(of), shape))
        case StructType(size, members):
            return np.dtype({"names": [m.name for m in members], "formats": [numpy_dtype(m.type) for m in members],
                             "offsets": [m.offset for m in members], "itemsize": size})
    raise AssertionError(f"no NumPy dtype for {t}")


@pytest.mark.filterwarnings(PYTHON2)
@pytest.mark.parametrize("path", NPY, ids=[p.name for p in NPY])
def test_npy_stored_types_are_numpys(path):
    """The goal of the stored type (spec/stored-array.md §2.6
    <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): from the
    IR alone, every described array's elements are NumPy's dtype, presented or not. The IR gives
    none only where NumPy's own reading has no bytes to type: an object array, a type of no bytes,
    or a long double, whose layout is the machine's."""
    _, stored, facts = described(path)
    for d, (_, _, bits, _, dtype) in against_numpy(path, stored, facts):
        long_double = dtype is not None and (dtype.kind, dtype.itemsize) in {("f", 12), ("f", 16), ("c", 24), ("c", 32)}
        if dtype is None or bits is None or long_double:
            assert d.stored_type is None, d.path
            continue
        assert d.stored_type is not None, d.path
        assert numpy_dtype(d.stored_type) == dtype, d.path


def latin1_name(s: str) -> str:
    """A link name the description gives as Latin-1 text, as h5py gives it: its bytes kept as
    surrogates."""
    return s.encode("latin-1").decode("utf-8", "surrogateescape")


@contextlib.contextmanager
def h5py_datasets(path: Path) -> Generator[list[tuple[StoredArray, h5py.Dataset]]]:
    """Each description of an HDF5 file's datasets with the dataset h5py opens, its files open
    while the context lasts: the description of the object the parser listed `k`th, by its
    element's path `objects/<k>`, is of the object at the path the description gives it. A file
    that names siblings is read as a store, whose description holds each file's by key, the key
    its elements' paths start with."""
    with build_read(path) as parsed:
        description = parsed.description
        stored = parsed.ir.stored_arrays()
        paths_of = [(a, parsed.ir.path(a.element)) for a in stored.arrays]
    assert isinstance(description, dict)
    with contextlib.ExitStack() as stack:
        files: dict[str | None, h5py.File] = {}
        out = []
        for a, at in paths_of:
            key, k = at.rsplit("/objects/", 1) if "files" in description else (None, at.removeprefix("objects/"))
            objects = (description if key is None else description["files"][key])["objects"]
            name = "/".join(s if isinstance(s, str) else latin1_name(s["latin1"]) for s in objects[int(k)]["segments"])
            if key not in files:
                files[key] = stack.enter_context(h5py.File(path if key is None else path.parent / key, "r"))
            out.append((a, files[key][name.encode("utf-8", "surrogateescape")]))
        yield out


def h5_name(b: bytes) -> str:
    """A name the HDF5 library gives, as the IR reads it: UTF-8, else Latin-1."""
    try:
        return b.decode("utf-8")
    except UnicodeDecodeError:
        return b.decode("latin-1")


def same_declarations(t: StoredType, tid: h5py.h5t.TypeID, at: str) -> None:
    """What a NumPy dtype does not hold, checked against the HDF5 library's datatype `tid`, by its
    class, so that a declaration the IR drops or adds shows, at any depth: an integer or a bitfield
    is an `int`, a float a `float`, an opaque type `bytes`; an enumeration is an `enum` of its
    members, a `bool` where it is one byte of exactly FALSE = 0 and TRUE = 1, or its integer where
    two of its names read alike; a fixed-length string is a `string` of its character set and
    padding."""
    cls = tid.get_class()
    if cls in (h5py.h5t.INTEGER, h5py.h5t.BITFIELD):
        assert isinstance(t, IntType), at
    elif cls == h5py.h5t.FLOAT:
        assert isinstance(t, FloatType), at
    elif cls == h5py.h5t.OPAQUE:
        assert isinstance(t, BytesType), at
    elif cls == h5py.h5t.ENUM:
        names = [h5_name(tid.get_member_name(i)) for i in range(tid.get_nmembers())]
        members = tuple(EnumMember(n, tid.get_member_value(i)) for i, n in enumerate(names))
        if len(set(names)) < len(names):
            assert isinstance(t, IntType), at
        elif isinstance(t, BoolType):
            assert tid.get_size() == 1, at
            assert sorted(members, key=lambda m: m.name) == [EnumMember("FALSE", 0), EnumMember("TRUE", 1)], at
        else:
            assert isinstance(t, EnumType), at
            assert t.members == members, at
    elif cls == h5py.h5t.STRING:
        assert isinstance(t, StringType), at
        assert isinstance(t.storage, BytesType), at
        assert t.encoding == ("ascii", "utf8")[tid.get_cset()], at
        assert t.end == ("null_terminated", "null_padded", "space_padded")[tid.get_strpad()], at
    elif cls == h5py.h5t.COMPOUND:
        assert isinstance(t, StructType), at
        assert len(t.members) == tid.get_nmembers(), at
        for i, m in enumerate(t.members):
            same_declarations(m.type, tid.get_member_type(i), f"{at}.{m.name}")
    elif cls == h5py.h5t.ARRAY:
        assert isinstance(t, ArrayType), at
        same_declarations(t.of, tid.get_super(), at)
    else:
        raise AssertionError(f"{at}: a datatype of class {cls} with a stored type")


@pytest.mark.parametrize("path", HDF5, ids=[p.name for p in HDF5])
def test_hdf5_stored_types_are_h5pys(path):
    """The goal of the stored type for HDF5: from the IR alone, every described dataset's elements
    are h5py's dtype, read or not, with the members of its enumerations and the character set and
    padding of its fixed-length strings the library's. The IR gives none where h5py's elements are
    objects: variable-length strings and sequences, and references, alone or in a compound. Where
    h5py reads more than the datatype declares, the IR keeps to the declaration, and no fixture has
    one: an opaque type h5py tags as a datetime is bytes, an enumeration of FALSE and TRUE wider
    than a byte an `enum`, a compound of two floats h5py reads as a complex number (its members
    named `r` and `i`) a `struct`, and a float not IEEE's or an integer of fewer bits than its
    bytes, which h5py converts, has none."""
    with h5py_datasets(path) as datasets:
        for d, ds in datasets:
            at = f"{path.name}: {ds.name}"
            if ds.dtype.hasobject:
                assert d.stored_type is None, at
                continue
            assert d.stored_type is not None, at
            assert numpy_dtype(d.stored_type) == ds.dtype, at
            same_declarations(d.stored_type, ds.id.get_type(), at)


def document(**changes: object) -> dict:
    """A document of every form the reader reads, its first description's members replaced by
    `changes`."""
    array = {
        "element": 3, "path": "a/b", "index": 0,
        "declarations": [{"element": 1, "member": 2, "range": [0, 4]}, {"object": None, "offset": 8, "length": 2}],
        "shape": [25, 12], "axes": [1, 0], "item_bits": 12, "pad_from": 1,
        "grid": {
            "axes": [{"list": [5, [10, 2]]}, {"each": 8}], "edge": "full",
            "sparse": {"fill": {"given": {"value": "AAA="}}},
        },
        "chains": [0],
        "unit_parameters": [{"chain": 0, "codec": 0, "name": "scale"}],
        "stored_type": {"kind": "int", "bits": 12, "signed": False, "order": None},
    }
    plain = {
        "element": 4, "path": None, "index": None, "declarations": [{"object": "x.bin", "offset": 0, "length": 1}],
        "shape": None, "axes": None, "item_bits": None, "pad_from": None, "grid": None, "chains": [],
        "unit_parameters": [], "stored_type": None,
    }
    # a dense grid, and sparse ones of the format's default and of no fill
    sparse = (None, {"fill": "format_default"}, {"fill": None})
    grids = [{"axes": [{"each": 2}], "edge": "short", "sparse": s} for s in sparse]
    gridded = [plain | {"element": 5 + k, "shape": [2], "item_bits": 8, "grid": g, "chains": [0]}
               for k, g in enumerate(grids)]
    source = {"source": {"element": 9, "member": None, "range": None}}
    chain = [{"name": "source", "parameters": {"id": {"value": 7}, "parameters": source}}]
    return {"chains": [chain], "arrays": [array | changes, plain, *gridded], "undescribed": False}


def filled(fill: object) -> dict:
    """The document, its first description's grid of the fill `fill`."""
    grid = {"axes": [{"list": [5, [10, 2]]}, {"each": 8}], "edge": "full", "sparse": {"fill": fill}}
    return document(grid=grid)


def refused(error: type[Exception], match: str, doc: dict) -> None:
    assert not jsonschema.Draft202012Validator(SCHEMA).is_valid(doc)
    with pytest.raises(error, match=match):
        read(json.dumps(doc))


def test_reads_every_form_of_the_document():
    plain = StoredArray(
        element=4, path=None, index=None, declarations=(ExtentPlace("x.bin", 0, 1),), shape=None, axes=None,
        item_bits=None, pad_from=None, grid=None, chains=(), unit_parameters=(), stored_type=None,
    )
    got = read(json.dumps(document()))
    assert [a.fill for a in got.arrays] == [Given(Value("AAA=")), None, None, "format_default", None]
    assert got == Stored(
        chains=((Codec("source", {"id": Value(7), "parameters": Source(ElementPlace(9, None, None))}),),),
        arrays=(
            StoredArray(
                element=3, path="a/b", index=0,
                declarations=(ElementPlace(1, 2, (0, 4)), ExtentPlace(None, 8, 2)),
                shape=(25, 12), axes=(1, 0), item_bits=12, pad_from=1,
                grid=Grid((Listed((5, (10, 2))), Each(8)), "full", Sparse(Given(Value("AAA=")))), chains=(0,),
                unit_parameters=(UnitParameter(0, 0, "scale"),), stored_type=IntType(12, False, None),
            ),
            plain,
            *(replace(plain, element=5 + k, shape=(2,), item_bits=8, grid=Grid((Each(2),), "short", s), chains=(0,))
              for k, s in enumerate((None, Sparse("format_default"), Sparse(None)))),
        ),
        undescribed=False,
    )
    jsonschema.validate(document(), SCHEMA)
    marked = {"chains": [], "arrays": [], "undescribed": True}
    assert read(json.dumps(marked)) == Stored((), (), True)
    listed = {"chains": [], "arrays": [], "undescribed": ["a/f.bin", "g.bin"]}
    assert read(json.dumps(listed)) == Stored((), (), ("a/f.bin", "g.bin"))
    for doc in (marked, listed):
        jsonschema.validate(doc, SCHEMA)


def test_reads_every_stored_type():
    """Each kind of stored type, nested, read from its JSON form, which the schema admits."""
    le = {"kind": "int", "bits": 32, "signed": False, "order": "little"}
    i64 = {"kind": "int", "bits": 64, "signed": True, "order": "little"}
    u8 = {"kind": "int", "bits": 8, "signed": False, "order": None}
    f4 = {"kind": "float", "format": "binary32", "order": "big"}
    four = {"kind": "bytes", "size": 4}
    types = [
        ("flag", 0, {"kind": "bool", "storage": u8}),
        ("z", 4, {"kind": "complex", "storage": {"kind": "array", "shape": [2], "of": f4}}),
        ("t", 12, {"kind": "instant", "unit": "s", "count": 1, "storage": i64}),
        ("name", 20, {"kind": "string", "encoding": "utf32", "end": "null_padded",
                      "storage": {"kind": "array", "shape": [3], "of": le}}),
        ("raw", 32, {"kind": "string", "encoding": None, "end": "null_padded", "storage": four}),
        ("dt", 36, {"kind": "duration", "unit": "ms", "count": 10, "storage": four}),
        ("level", 40, {"kind": "enum", "members": [{"name": "LOW", "value": -1}, {"name": "HIGH", "value": 9}],
                       "storage": u8}),
        ("tag", 41, {"kind": "string", "encoding": "ascii", "end": "space_padded",
                     "storage": {"kind": "bytes", "size": 3}}),
    ]
    struct = {"kind": "struct", "size": 44, "members": [{"name": n, "offset": o, "type": t} for n, o, t in types]}
    doc = document(stored_type=struct)
    jsonschema.validate(doc, SCHEMA)
    u32, f32 = IntType(32, False, "little"), FloatType("binary32", "big")
    assert read(json.dumps(doc)).arrays[0].stored_type == StructType(44, (
        StructMember("flag", 0, BoolType(IntType(8, False, None))),
        StructMember("z", 4, ComplexType(ArrayType((2,), f32))),
        StructMember("t", 12, InstantType("s", 1, IntType(64, True, "little"))),
        StructMember("name", 20, StringType("utf32", "null_padded", ArrayType((3,), u32))),
        StructMember("raw", 32, StringType(None, "null_padded", BytesType(4))),
        StructMember("dt", 36, DurationType("ms", 10, BytesType(4))),
        StructMember("level", 40, EnumType((EnumMember("LOW", -1), EnumMember("HIGH", 9)), IntType(8, False, None))),
        StructMember("tag", 41, StringType("ascii", "space_padded", BytesType(3))),
    ))


def test_refuses_a_stored_type_of_no_kind():
    refused(ValueError, r"arrays\[0\]\.stored_type: missing kind", document(stored_type={"size": 2}))


def test_refuses_a_stored_type_of_an_unknown_kind():
    refused(ValueError, r"stored_type\.kind: 'decimal' is not one of", document(stored_type={"kind": "decimal"}))


def test_refuses_a_stored_type_with_an_unknown_member():
    refused(ValueError, r"stored_type: unknown extra", document(stored_type={"kind": "bytes", "size": 2, "extra": 1}))


def test_refuses_an_unknown_byte_order():
    t = {"kind": "float", "format": "binary32", "order": "middle"}
    refused(ValueError, r"stored_type\.order: 'middle' is not one of", document(stored_type=t))


def test_refuses_an_integer_of_no_bits():
    t = {"kind": "int", "bits": 0, "signed": True, "order": None}
    refused(ValueError, r"stored_type\.bits: 0 is below 1", document(stored_type=t))


def test_refuses_a_time_of_no_count():
    t = {"kind": "instant", "unit": "s", "count": 0, "storage": {"kind": "bytes", "size": 8}}
    refused(ValueError, r"stored_type\.count: 0 is below 1", document(stored_type=t))


def test_refuses_an_unknown_float_format():
    t = {"kind": "float", "format": "binary128", "order": "big"}
    refused(ValueError, r"stored_type\.format: 'binary128' is not one of", document(stored_type=t))


def test_refuses_an_unknown_string_end():
    t = {"kind": "string", "encoding": "ascii", "end": "exact", "storage": {"kind": "bytes", "size": 2}}
    refused(ValueError, r"stored_type\.end: 'exact' is not one of", document(stored_type=t))


def test_refuses_an_unknown_string_encoding():
    t = {"kind": "string", "encoding": "utf16", "end": "null_padded", "storage": {"kind": "bytes", "size": 2}}
    refused(ValueError, r"stored_type\.encoding: 'utf16' is not one of", document(stored_type=t))


def test_refuses_an_enumeration_name_that_is_not_a_string():
    u8 = {"kind": "int", "bits": 8, "signed": False, "order": None}
    t = {"kind": "enum", "members": [{"name": 1, "value": 1}], "storage": u8}
    refused(TypeError, r"stored_type\.members\[0\]\.name", document(stored_type=t))


def test_refuses_an_enumeration_value_that_is_not_an_integer():
    u8 = {"kind": "int", "bits": 8, "signed": False, "order": None}
    t = {"kind": "enum", "members": [{"name": "A", "value": 1.5}], "storage": u8}
    refused(TypeError, r"stored_type\.members\[0\]\.value", document(stored_type=t))


def test_refuses_an_unknown_time_unit():
    t = {"kind": "duration", "unit": "fortnight", "count": 1, "storage": {"kind": "bytes", "size": 8}}
    refused(ValueError, r"stored_type\.unit: 'fortnight' is not one of", document(stored_type=t))


def test_refuses_an_array_type_of_no_axes():
    t = {"kind": "array", "shape": [], "of": {"kind": "bytes", "size": 1}}
    refused(ValueError, r"stored_type\.shape: an array of no axes", document(stored_type=t))


def test_refuses_a_struct_member_missing_its_offset():
    t = {"kind": "struct", "size": 1, "members": [{"name": "a", "type": {"kind": "bytes", "size": 1}}]}
    refused(ValueError, r"stored_type\.members\[0\]: missing offset", document(stored_type=t))


def test_refuses_a_signedness_that_is_not_a_boolean():
    t = {"kind": "int", "bits": 8, "signed": 1, "order": None}
    refused(TypeError, r"stored_type\.signed: expected", document(stored_type=t))


def test_refuses_a_value_of_another_type():
    refused(TypeError, r"arrays\[0\]\.shape\[0\]: expected an integer", document(shape=["25", 12]))


def test_refuses_a_missing_member():
    doc = document()
    del doc["arrays"][0]["grid"]["sparse"]
    refused(ValueError, r"arrays\[0\]\.grid: missing sparse", doc)


def test_refuses_an_unknown_member_of_a_description():
    refused(ValueError, r"arrays\[0\]: unknown extra", document(extra=1))


def test_refuses_an_unknown_member_of_the_document():
    refused(ValueError, "stored arrays: unknown version", {**document(), "version": 0})


def test_refuses_an_undescribed_mark_of_another_type():
    refused(TypeError, "undescribed: expected", {**document(), "undescribed": 1})


def test_refuses_an_undescribed_key_that_is_not_a_string():
    refused(TypeError, r"undescribed\[0\]: expected", {**document(), "undescribed": [1]})


def test_refuses_an_undescribed_key_listed_twice():
    refused(ValueError, "undescribed: a listed twice", {**document(), "undescribed": ["a", "b", "a"]})


def test_refuses_a_negative_integer():
    refused(ValueError, r"arrays\[0\]\.shape\[0\]: -1 is below 0", document(shape=[-1, 12]))


def test_refuses_item_bits_of_0():
    refused(ValueError, r"arrays\[0\]\.item_bits: 0 is below 1", document(item_bits=0))


def test_refuses_units_0_long():
    grid = {"axes": [{"list": [5, [10, 2]]}, {"each": 0}], "edge": "full", "sparse": None}
    refused(ValueError, r"axes\[1\]\.each: 0 is below 1", document(grid=grid))


def test_refuses_a_listed_unit_0_long():
    grid = {"axes": [{"list": [0, [10, 2]]}, {"each": 8}], "edge": "full", "sparse": None}
    refused(ValueError, r"list\[0\]: 0 is below 1", document(grid=grid))


def test_refuses_a_run_of_one_unit():
    grid = {"axes": [{"list": [5, [10, 1]]}, {"each": 8}], "edge": "full", "sparse": None}
    refused(ValueError, r"list\[1\]\[1\]: 1 is below 2", document(grid=grid))


def test_refuses_a_place_of_neither_element_nor_object():
    refused(ValueError, "names neither an element nor an object", document(declarations=[{"offset": 0, "length": 1}]))


def test_refuses_a_place_with_an_unknown_member():
    place = {"element": 1, "member": None, "range": None, "extra": 1}
    refused(ValueError, r"declarations\[0\]: unknown extra", document(declarations=[place]))


def test_refuses_a_place_of_both_element_and_object():
    place = {"element": 1, "member": None, "range": None, "object": None}
    refused(ValueError, r"declarations\[0\]: unknown object", document(declarations=[place]))


def test_refuses_a_parameter_of_neither_value_nor_source():
    refused(ValueError, "exactly one of value and source", filled({"given": {"bytes": "AAA="}}))


def test_refuses_a_parameter_of_both_value_and_source():
    given = {"value": "AAA=", "source": {"element": 1, "member": None, "range": None}}
    refused(ValueError, "exactly one of value and source", filled({"given": given}))


@pytest.mark.parametrize("value", ["A?A=", "==", "AAAA==", "AAA"])
def test_refuses_a_fill_value_that_is_not_base64(value):
    refused(ValueError, r"sparse\.fill\.given\.value: not base64", filled({"given": {"value": value}}))


def test_refuses_an_axis_of_neither_each_nor_list():
    grid = {"axes": [{"every": 5}, {"each": 8}], "edge": "full", "sparse": None}
    refused(ValueError, "exactly one of each and list", document(grid=grid))


def test_refuses_an_edge_of_neither_full_nor_short():
    grid = {"axes": [{"each": 5}, {"each": 8}], "edge": "padded", "sparse": None}
    refused(ValueError, "neither 'full' nor 'short'", document(grid=grid))


def test_refuses_a_fill_of_no_form():
    refused(ValueError, "'zero' is not a fill", filled("zero"))
    refused(ValueError, "'undefined' is not a fill", filled("undefined"))


def test_refuses_a_fill_outside_a_sparse_grid():
    doc = document()
    doc["arrays"][0]["fill"] = "format_default"
    refused(ValueError, r"arrays\[0\]: unknown fill", doc)


def test_refuses_a_range_that_is_not_a_pair():
    place = {"element": 1, "member": None, "range": [0, 4, 8]}
    refused(ValueError, "expected two integers, got 3", document(declarations=[place]))


type Astropy = Any
"""an object of astropy's, which is unannotated: an HDU, a list of them"""


def astropy_rows(hdu: Astropy) -> np.dtype:
    """astropy's dtype of a table's rows as the file stores them, but for the two kinds of column the
    IR types by the standard's declaration: a logical (`L`), the byte `T`, `F` or 0, which astropy
    reads as a signed byte, is an unsigned one, since no logical type of the IR's is a byte of
    those values; and a variable-length array's descriptor (`P`, `Q`), which astropy reads as an
    array of two integers, is a struct of its count `n` and its offset `o`."""
    raw = np.ndarray.view(hdu.data, np.ndarray).dtype
    if isinstance(hdu, fits.TableHDU):
        return raw
    names = raw.names
    fields: Any = raw.fields
    assert names is not None
    formats, offsets = [], []
    for name in names:
        of, offset = fields[name][:2]
        letter = hdu.columns[name].format.lstrip("0123456789")[:1]
        if letter == "L":
            of = np.dtype(("u1", of.shape)) if of.shape else np.dtype("u1")
        elif letter in "PQ":
            of = np.dtype([("n", of.base), ("o", of.base)])
        formats.append(of)
        offsets.append(offset)
    return np.dtype({"names": list(names), "formats": formats, "offsets": offsets, "itemsize": raw.itemsize})


def astropy_dtype(hdus: Astropy, tables: Astropy, i: int) -> np.dtype | None:
    """astropy's dtype of the array of HDU `i` of `hdus`, the values unscaled: an image's as
    stored; a tile-compressed image's, the pixels it decompresses, or a quantized image's 4-byte
    integers, big-endian; a table's rows' ([`astropy_rows`]). `tables` are the HDUs with their
    images compressed. None where astropy reads no data of it."""
    try:
        hdu, table = hdus[i], tables[i]
        data = hdu.data
        rows = astropy_rows(hdu) if data is not None and isinstance(hdu, (fits.BinTableHDU, fits.TableHDU)) else None
    except Exception:  # noqa: BLE001  (whatever astropy raises of an HDU or columns it does not read)
        return None
    if data is None or rows is not None:
        return rows
    if isinstance(hdu, fits.CompImageHDU):
        quantized = table.header["ZBITPIX"] < 0 and {"ZSCALE", "ZZERO"} <= set(table.columns.names)
        return np.dtype(">i4") if quantized else data.dtype.newbyteorder(">")
    return data.dtype


def against_astropy(path: Path) -> tuple[int, set[tuple[str, int | None]]]:
    """Each array of the FITS file at `path` against astropy ([`test_fits_stored_types_are_astropys`]
    says how): the arrays compared, and those astropy reads no data of, by key and index."""
    with build_read(path) as parsed:
        stored = parsed.ir.stored_arrays()
        keyed = [(a, parsed.ir.path(a.element) or "") for a in stored.arrays]
    unscaled = {"do_not_scale_image_data": True}
    typed, skipped = 0, set()
    with (contextlib.ExitStack() as stack, warnings.catch_warnings()):
        warnings.simplefilter("ignore")
        tables: Astropy = stack.enter_context(fits.open(path, disable_image_compression=True, **unscaled))
        images: Astropy = stack.enter_context(fits.open(path, **unscaled))
        for a, key in keyed:
            at = f"{path.name}: {key}[{a.index}]"
            # the first decoding codec of each chain, after its value codecs
            decoding = (tuple(k for k in stored.chains[n] if k.name != "scale_offset") for n in a.chains)
            first = [c[0].name for c in decoding if c]
            if "source" in first[:1]:
                assert a.stored_type is None, at
                continue
            # an array of no grid has a type where its source leaves none in doubt, as with one
            # (test_stored_types_every_format.py checks which have one); it is compared where it has
            if a.grid is None and a.stored_type is None:
                continue
            assert a.stored_type is not None, at
            got = numpy_dtype(a.stored_type)
            i = int(key.removeprefix("stream/").split("/")[1])
            tiled = i < len(tables) and tables[i].header.get("ZIMAGE", False) is True
            if a.index == (2 if tiled else 1):
                assert got == np.dtype("V1"), at
                continue
            want = astropy_dtype(images if tiled and a.index == 0 else tables, tables, i)
            if want is None:
                skipped.add((key, a.index))
                continue
            assert got == want, at
            typed += 1
    return typed, skipped


@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
@pytest.mark.parametrize("path", FITS, ids=[p.name for p in FITS])
def test_fits_stored_types_are_astropys(path):
    """The goal of the stored type for FITS: from the IR alone, every array a reader can decode (its
    chains, where it has a grid, are not the source's own codec) has a stored type, and that type is
    astropy's dtype of the array, the values unscaled: an image's, big-endian; a table's rows', a
    binary table's columns at their offsets ([`astropy_rows`] says where the IR keeps to the
    standard), an ASCII table's text at its `TBCOLn`; a tile-compressed image's, the pixels
    astropy decompresses, or a quantized image's 4-byte integers, which it decodes before it
    dequantizes them, big-endian as the codecs' entries make them (astropy decompresses to the
    machine's order; formats/fits/tests/test_fits_stored.py decodes each tile through its chain by
    the description's stored type, against astropy's values); a heap's, bytes. An array a reader
    cannot decode has none. The arrays astropy does not read are listed, and so are the fixtures of
    which it reads none. No fixture has a TDIMn the IR reads otherwise than astropy, which shapes a
    column of numbers whose TDIMn holds fewer than its values, and one value by a TDIMn of one axis,
    where the IR keeps the flat values and the one value."""
    typed, skipped = against_astropy(path)
    assert skipped == ASTROPY_DOES_NOT_READ.get(path.name, set())
    assert typed > 0 or path.name in NO_ARRAY_COMPARED


# the arrays the IR types of which astropy reads no data, by fixture: a table's two columns of one
# name (the IR's rows are bytes) or columns of no TTYPEn (the IR names them `col<n>`), which astropy
# refuses; and tile-compressed images astropy does not open, a tile's row missing or no ZTILEn
ASTROPY_DOES_NOT_READ = {
    "fits_bintable_same_name.fits": {("hdus/1/header", 0)},
    "fits_bintable_unnamed.fits": {("hdus/1/header", 0)},
    "fits_comp_hand_absent_tile.fits": {("hdus/1/header", 0)},
    "fits_comp_hand_no_ztile.fits": {("hdus/1/header", 0)},
}
# the fixtures of which no array is compared: those above whose one array astropy does not read,
# and rows that are not their fields' bytes, which the IR gives no grid
NO_ARRAY_COMPARED = {"fits_bintable_same_name.fits", "fits_bintable_unnamed.fits", "fits_bintable_short_form.fits"}


def test_fits_stored_types_of_files_no_fixture_holds_are_astropys(tmp_path):
    """The FITS goal test on files no fixture holds: a binary table whose TDIMn shape a column of
    numbers, of characters (each string the first axis's width), of logicals and of one number,
    and an ASCII table of every column form; and a logical's stored type is an enumeration of `T`
    and `F`."""
    strings = np.array([[b"ab", b"cdefg", b"", b"x"]] * 2, dtype="S5")
    columns = [
        fits.Column(name="strs", format="20A", dim="(5,4)", array=strings),
        fits.Column(name="mat", format="6E", dim="(2,3)", array=np.arange(12, dtype=">f4").reshape(2, 3, 2)),
        fits.Column(name="flags", format="4L", dim="(2,2)", array=np.array([[[True, False], [False, True]]] * 2)),
        fits.Column(name="one", format="L", array=np.array([True, False])),
        fits.Column(name="cell", format="1E", dim="(1,1)", array=np.ones((2, 1, 1), dtype=">f4")),
    ]
    binary = tmp_path / "tdim.fits"
    fits.HDUList([fits.PrimaryHDU(), fits.BinTableHDU.from_columns(columns)]).writeto(binary)
    ascii_columns = [
        fits.Column(name="i", format="I6", array=np.array([1, 2])),
        fits.Column(name="f", format="F8.3", array=np.array([1.5, 2.5])),
        fits.Column(name="e", format="E12.4", array=np.array([1e5, 2e-5])),
        fits.Column(name="d", format="D14.6", array=np.array([1e10, 2e-10])),
        fits.Column(name="a", format="A5", array=np.array([b"ab", b"cdefg"])),
    ]
    text = tmp_path / "ascii.fits"
    fits.HDUList([fits.PrimaryHDU(), fits.TableHDU.from_columns(ascii_columns)]).writeto(text)
    for path in (binary, text):
        typed, skipped = against_astropy(path)
        assert (typed, skipped) == (1, set()), path.name
    with build_read(binary) as parsed:
        row = parsed.ir.stored_arrays().arrays[0].stored_type
    assert isinstance(row, StructType)
    logical = EnumType((EnumMember("true", ord("T")), EnumMember("false", ord("F"))), IntType(8, False, None))
    assert row.members[3].type == logical
    assert row.members[2].type == ArrayType((2, 2), logical)


def decimal(b: bytes) -> Fraction:
    """The number a value codec's parameter place holds, as the `scale_offset` entry reads it
    (spec/stored-array.md §3.2 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#32-the-list>):
    a decimal in ASCII, the place's bytes all of it, its exponent marked E or D, exactly."""
    text = b.decode("ascii")
    assert re.fullmatch(r"[+-]?(\d+\.?\d*|\.\d+)([EeDd][+-]?\d+)?", text), b
    return Fraction(re.sub("[Dd]", "e", text))


def ref_bytes(parsed: Any, value: Any) -> bytes:
    """The bytes of a unit's value or of a place: each range's, in order."""
    parts = value.parts if hasattr(value, "parts") else (value,)
    return b"".join(parsed.bytes((p.source, p.offset, p.length)) for p in parts)


def scale_numbers(parsed: Any, codec: Codec) -> tuple[Fraction, Fraction]:
    """A `scale_offset` codec's slope and intercept, exactly: each a value, or the decimal its place
    holds; absent, 1 and 0."""

    def number(name: str, default: int) -> Fraction:
        p = codec.parameters.get(name)
        if p is None:
            return Fraction(default)
        if isinstance(p, Value):
            return Fraction(p.value)  # type: ignore[arg-type]
        assert isinstance(p, Source)
        return decimal(ref_bytes(parsed, parsed.place(p.place)))

    return number("slope", 1), number("intercept", 0)


def through_values(parsed: Any, chain: tuple[Codec, ...], values: np.ndarray) -> np.ndarray:
    """`values`, the elements of a unit as its decoding codecs leave them, taken through the value
    codecs that start `chain`, from the last to the first, as their entries say: `scale_offset`'s
    `stored × slope + intercept`, to an `int` output exactly (its slope 1, its intercept an
    integer), to a `float` output computed in binary64 and rounded to its format."""
    for codec in reversed(chain):
        if codec.name != "scale_offset":
            continue
        slope, intercept = scale_numbers(parsed, codec)
        output = codec.parameters["output"]
        assert isinstance(output, Value)
        out = read_type(output.value)
        dtype = numpy_dtype(out)
        if isinstance(out, IntType):
            assert slope == 1, codec
            assert intercept.denominator == 1, codec
            values = np.array([int(v) + int(intercept) for v in values.ravel()], dtype).reshape(values.shape)
        else:
            values = (values.astype("f8") * float(slope) + float(intercept)).astype(dtype)
    return values


def images_against_astropy(path: Path) -> tuple[int, int]:
    """Each image of the FITS file at `path` against astropy's values, as
    `test_fits_images_values_are_astropys` says; the number compared, and of those the number with
    a value codec."""
    compared = scaled = 0
    with build_read(path) as parsed, warnings.catch_warnings():
        warnings.simplefilter("ignore")
        stored = parsed.ir.stored_arrays()
        # a tile-compressed image is a table here, its tiles test_fits_stored.py's
        with fits.open(path, disable_image_compression=True) as hdus:
            for k, a in enumerate(stored.arrays):
                key = parsed.ir.path(a.element) or ""
                at = f"{path.name}: {key}"
                chain = stored.chains[a.chains[0]] if a.chains else ()
                # an image's pixels, which a file in gzip or bzip2 holds in what its stream decodes to
                if key.startswith("stream/") or a.index != 0 or a.stored_type is None:
                    continue
                hdu = hdus[int(key.split("/")[1])]
                # astropy gives an image with a BLANK card floats, its undefined pixels NaN: no value
                # codec of this change's
                if not isinstance(hdu, (fits.PrimaryHDU, fits.ImageHDU)) or "BLANK" in hdu.header:
                    continue
                assert all(c.name == "scale_offset" for c in chain), at
                want = hdu.data
                units = list(parsed.ir.units(k))
                if want is None or not units:
                    continue
                [unit] = units
                stored_values = np.frombuffer(ref_bytes(parsed, parsed.unit(unit)), numpy_dtype(a.stored_type))
                got = through_values(parsed, chain, stored_values.reshape(a.shape)).reshape(want.shape)
                compared += 1
                scaled += bool(chain)
                if chain and (want.dtype.kind, want.dtype.itemsize) == ("f", 4):
                    # astropy scales an image of 8 or 16 bits, or of binary32, in binary32, BSCALE,
                    # BZERO and each step rounded to it: the codec's binary64 values are more precise.
                    # The same steps on the IR's elements and numbers are astropy's values exactly;
                    # and the test's binary64 model of the codec, from the numbers just checked, is
                    # within those roundings of them wherever astropy's is finite (a NaN or infinite
                    # pixel, or a scale or product past binary32, has no rounding to bound)
                    assert (got.dtype.kind, got.dtype.itemsize) == ("f", 8), at
                    [codec] = chain
                    slope, intercept = scale_numbers(parsed, codec)
                    x = stored_values.reshape(want.shape)
                    theirs = x.astype("f4")
                    if slope != 1:
                        np.multiply(theirs, float(slope), theirs)
                    if intercept != 0:
                        theirs += float(intercept)
                    np.testing.assert_array_equal(theirs, want, err_msg=at)
                    product = np.abs(x.astype("f8") * float(slope))
                    bound = 2.0**-22 * (product + abs(float(intercept)) + np.abs(want.astype("f8")))
                    finite = np.isfinite(want)
                    assert np.all(np.isfinite(got[finite])), at
                    assert np.all(np.abs(got - want.astype("f8"))[finite] <= bound[finite]), at
                else:
                    assert (got.dtype.kind, got.dtype.itemsize) == (want.dtype.kind, want.dtype.itemsize), at
                    np.testing.assert_array_equal(got, want, err_msg=at)
    return compared, scaled


@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
@pytest.mark.parametrize("path", FITS, ids=[p.name for p in FITS])
def test_fits_images_values_are_astropys(path):
    """The goal of the value codec `scale_offset` for FITS: from the IR alone, an image's elements,
    read by its stored type and taken through its chain's value codecs, are the values astropy
    gives it, scaled by `BSCALE` and `BZERO`: an integer of the other signedness where their
    numbers are the standard's convention for unsigned integers (`BSCALE` 1 and `BZERO` 2^(n-1))
    or for signed bytes (`BZERO` -128), and otherwise the same numbers, exactly where astropy
    computes them in binary64; where it computes them in binary32, the IR's elements and numbers
    are those it computes from. A tile-compressed image's tiles, which take decoding codecs first,
    are formats/fits/tests/test_fits_stored.py's."""
    images_against_astropy(path)


@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
def test_the_fits_fixtures_hold_scaled_images():
    """The goal test reaches images with a value codec: the four fixtures' (a scale and an offset,
    unsigned integers of 16 and 32 bits, and an extension's unsigned integers)."""
    reached = [images_against_astropy(path) for path in FITS]
    assert sum(scaled for _, scaled in reached) == 4


def fits_image(path: Path, bitpix: int, values: list[int] | list[float], cards: tuple[tuple[str, str], ...]) -> Path:
    """A FITS file of one primary image of BITPIX `bitpix` holding `values`, with the cards `cards`
    (each keyword and its value field as written) after its axes."""
    header = [("SIMPLE", "T"), ("BITPIX", str(bitpix)), ("NAXIS", "1"), ("NAXIS1", str(len(values))), *cards]
    text = "".join(f"{f'{k:<8}= {v:>20}':<80}" for k, v in header) + f"{'END':<80}"
    dtype = {8: "u1", 16: ">i2", 32: ">i4", 64: ">i8", -32: ">f4", -64: ">f8"}[bitpix]
    data = np.array(values, dtype).tobytes()
    path.write_bytes(text.encode().ljust(2880, b" ") + data.ljust(2880, b"\0"))
    return path


@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
def test_fits_images_of_cards_no_fixture_holds_are_astropys(tmp_path):
    """As `test_fits_images_values_are_astropys`, of cards the fixtures lack: the conventions
    written as reals and in exponent form, of 16 and 64 bits, and signed bytes; a scale and an
    offset that cancel, of 16 and 32 bits, and of floats of 32 bits; and of floats of 64 bits, an
    exponent marked D. (astropy refuses signed bytes whose BZERO is written as a real: it takes
    them as the convention's, then adds the real to them.)"""
    small, large = [-32768, -1, 0, 1, 3, 32767], [-(2**63), -1, 0, 1, 3, 2**63 - 1]
    cases: list[tuple[int, list[int] | list[float], tuple[tuple[str, str], ...]]] = [
        (16, small, (("BSCALE", "1.0"), ("BZERO", "32768."))),
        (16, small, (("BZERO", "3.2768E4"),)),
        (64, large, (("BSCALE", "1.0"), ("BZERO", "9223372036854775808"))),
        (8, [0, 1, 127, 128, 255], (("BZERO", "-128"),)),
        (16, small, (("BSCALE", "0.1"), ("BZERO", "-0.3"))),
        (32, [-(2**31), -1, 0, 1, 3, 2**31 - 1], (("BSCALE", "0.1"), ("BZERO", "-0.3"))),
        (-64, [-1.5, 0.0, 0.1, 3.0, 1e300], (("BSCALE", "2.5"), ("BZERO", "1.5D0"))),
        (-32, [-1.5, 0.0, 0.1, 3.0, 1e30], (("BSCALE", "0.1"), ("BZERO", "-0.3"))),
    ]
    for k, (bitpix, values, cards) in enumerate(cases):
        path = fits_image(tmp_path / f"scaled_{k}.fits", bitpix, values, cards)
        assert images_against_astropy(path) == (1, 1), (bitpix, cards)


def tiled(tmp_path: Path, name: str, data: np.ndarray, kind: str, **cards: object) -> StoredArray:
    """The description of a tile-compressed image of `data` in `kind`, written by astropy, with the
    `cards` set in its table's header."""
    path = tmp_path / name
    image = fits.CompImageHDU(data, compression_type=kind, quantize_level=0.0 if data.dtype.kind == "f" else 16.0)
    fits.HDUList([fits.PrimaryHDU(), image]).writeto(path)
    with fits.open(path, mode="update", disable_image_compression=True) as f:
        table: Astropy = f[1]
        for k, v in cards.items():
            table.header[k] = v
    with build_read(path) as parsed:
        return next(a for a in parsed.ir.stored_arrays().arrays if a.index == 0 and a.shape == data.shape)


def test_a_tile_compressed_image_s_own_codec_gives_no_stored_type(tmp_path):
    """A RICE_1 image whose BYTEPIX is not its elements' bytes has the codec `source` as its first
    chain, which gives no byte order: the image has no stored type."""
    data = (np.arange(64, dtype=np.int16) * 7).reshape(8, 8)
    plain = tiled(tmp_path, "rice.fits", data, "RICE_1")
    assert plain.stored_type == IntType(16, True, "big")
    d = tiled(tmp_path, "bytepix.fits", data, "RICE_1", ZVAL2=4)
    assert d.grid is not None
    assert d.stored_type is None


def test_an_image_readers_do_not_agree_on_has_no_stored_type(tmp_path):
    """A float image that is not quantized, whose header has a ZSCALE card, is one readers do not
    agree on: it has no grid, and no stored type."""
    data = np.linspace(0, 1, 64, dtype=np.float32).reshape(8, 8)
    plain = tiled(tmp_path, "gzip.fits", data, "GZIP_1")
    assert plain.stored_type == FloatType("binary32", "big")
    d = tiled(tmp_path, "zscale.fits", data, "GZIP_1", ZSCALE=2.0)
    assert d.grid is None
    assert d.stored_type is None


# (zarr_format, dtype, the bytes codec's endian, sharded): every core type of Zarr v3 in both orders,
# sharded and not, and every kind of NumPy dtype a Zarr v2 array declares
ZARR_TYPES = [
    *((2, t, None, False) for t in ("|b1", "|i1", ">u2", "<i4", ">u8", ">f2", "<f4", ">f8", "<c8", ">c16", "|S5",
                                     ">U3", "|V4", "<M8[s]", ">m8[10ms]", [("a", ">u2"), ("b", "|u1")])),
    *((3, t, e, s) for t in ("bool", "int8", "uint8", "int16", "uint32", "int64", "uint64", "float16", "float32",
                             "float64", "complex64", "complex128")
      for e in ("little", "big") for s in (False, True)),
]


@pytest.mark.parametrize(("zarr_format", "dtype", "endian", "sharded"), ZARR_TYPES)
def test_zarr_stored_types_are_zarr_pythons(tmp_path, zarr_format, dtype, endian, sharded):
    """The goal of the stored type for Zarr: from the IR alone, an array zarr-python writes has
    zarr-python's dtype, in the byte order the store lays its elements out in: a Zarr v2 array's
    `dtype`'s, a Zarr v3 array's the `bytes` codec's `endian`, a sharded array's its inner `bytes`
    codec's (zarr-python's own v3 dtype is in the machine's order)."""
    kwargs: dict[str, Any] = {"shards": (4,)} if sharded else {}
    if zarr_format == 3:
        kwargs["serializer"] = BytesCodec(endian=endian)
    z = zarr.create_array(tmp_path / "a.zarr", shape=(8,), chunks=(2,), zarr_format=zarr_format,
                          dtype=np.dtype(dtype) if zarr_format == 2 else dtype,
                          fill_value=None if zarr_format == 2 else 0, **kwargs)
    want = z.metadata.dtype.to_native_dtype()
    if zarr_format == 3 and want.itemsize > 1:
        want = want.newbyteorder("<" if endian == "little" else ">")
    with build_read(tmp_path / "a.zarr") as parsed:
        (d,) = parsed.ir.stored_arrays().arrays
    assert d.stored_type is not None
    assert numpy_dtype(d.stored_type) == want


@pytest.mark.parametrize("dtype", [
    [("a", "<i2", (2, 3)), ("b", "<f4")],
    [("a", ">u4", 3)],
    [("p", [("x", "<f8", (2,)), ("y", "|u1")], (2,))],
], ids=["shape", "count", "nested"])
def test_a_zarr2_subarray_field_has_its_stored_type(tmp_path, dtype):
    """A struct field with a subarray shape, which zarr-python 2 wrote as a JSON list or integer (zarr-python 3
    writes a subarray field as void bytes): the stored type is NumPy's dtype of the field list."""
    as_json = json.loads(json.dumps(dtype))  # tuples as lists, as the `.zarray` holds them
    t = zarr_stored_type(tmp_path, zarr2_document(as_json))
    assert t is not None
    assert numpy_dtype(t) == np.dtype(dtype)


def zarr_stored_type(tmp_path: Path, document: dict) -> StoredType | None:
    """The stored type of the one array of a store whose root is an array of `document`: a Zarr v3
    `zarr.json` where it has a `node_type`, else a Zarr v2 `.zarray`. The array has `item_bits` (but
    an object array's), without which it never has a stored type."""
    v3 = "node_type" in document
    tmp_path.mkdir(exist_ok=True)
    (tmp_path / ("zarr.json" if v3 else ".zarray")).write_text(json.dumps(document))
    with build_read(tmp_path) as parsed:
        (d,) = parsed.ir.stored_arrays().arrays
    assert d.item_bits is not None or document.get("dtype") == "|O"
    return d.stored_type


def zarr2_document(dtype: object, **changes: object) -> dict:
    return {"zarr_format": 2, "shape": [4], "chunks": [2], "dtype": dtype, "compressor": None, "fill_value": None,
            "order": "C", "filters": None, **changes}


def zarr3_document(data_type: str, codecs: list) -> dict:
    return {"zarr_format": 3, "node_type": "array", "shape": [4], "data_type": data_type, "fill_value": 0,
            "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [2]}},
            "chunk_key_encoding": {"name": "default"}, "codecs": codecs}


def test_a_zarr2_object_array_has_no_stored_type(tmp_path):
    filters = [{"id": "vlen-utf8"}]
    assert zarr_stored_type(tmp_path, zarr2_document("|O", filters=filters)) is None


def test_a_zarr2_type_of_the_machine_s_byte_order_has_no_stored_type(tmp_path):
    assert zarr_stored_type(tmp_path, zarr2_document("|u2")) is None


def test_a_zarr2_long_double_has_no_stored_type(tmp_path):
    assert zarr_stored_type(tmp_path, zarr2_document("<f16")) is None


def test_a_zarr2_datetime_of_no_unit_has_no_stored_type(tmp_path):
    assert zarr_stored_type(tmp_path, zarr2_document("<M8")) is None


def test_a_zarr3_number_whose_bytes_codec_declares_no_order_has_no_stored_type(tmp_path):
    """The `bytes` codec of a type of more than one byte without `endian`; of one byte, the type is
    known."""
    assert zarr_stored_type(tmp_path, zarr3_document("uint8", [{"name": "bytes"}])) == IntType(8, False, None)
    assert zarr_stored_type(tmp_path, zarr3_document("uint16", [{"name": "bytes"}])) is None


def test_a_zarr3_number_another_codec_lays_out_has_no_stored_type(tmp_path):
    """A codec other than `bytes` lays the elements out, in an order of its own."""
    codecs = [{"name": "someone.packer"}]
    assert zarr_stored_type(tmp_path, zarr3_document("float32", codecs)) is None



def test_a_zarr3_number_after_a_codec_that_does_not_read_has_no_stored_type(tmp_path):
    """A codec whose configuration is not an object, among the document's codecs or a shard's inner
    ones, could be one that changes the elements before `bytes` lays them out: no element, even of
    one byte, has a stored type."""
    codecs = [{"name": "someone.reorder", "configuration": 5}, {"name": "bytes", "configuration": {"endian": "big"}}]
    assert zarr_stored_type(tmp_path / "top", zarr3_document("int16", codecs)) is None
    sharding = {"chunk_shape": [1], "codecs": codecs, "index_codecs": [{"name": "bytes", "configuration": {}}]}
    sharded = [{"name": "sharding_indexed", "configuration": sharding}]
    assert zarr_stored_type(tmp_path / "inner", zarr3_document("int16", sharded)) is None
    sharding["codecs"] = [{"name": "someone.reorder", "configuration": 5}, {"name": "bytes"}]
    assert zarr_stored_type(tmp_path / "byte", zarr3_document("uint8", sharded)) is None


def read_dtype(t: StoredType) -> np.dtype:
    """NumPy's dtype of an element of the stored type `t` once a reader has it: an unsigned integer
    of fewer than 8 bits, which a reader unpacks, `uint8`; any other, [`numpy_dtype`]'s."""
    if isinstance(t, IntType) and t.bits < 8 and not t.signed:
        return np.dtype("u1")
    return numpy_dtype(t)


def against_pydicom(path: Path) -> tuple[int, set[str]]:
    """Each array of the DICOM file at `path` against pydicom ([`test_dicom_stored_types_are_pydicoms`]
    says how): the arrays compared, and the keys of those not compared here."""
    with build_read(path) as parsed:
        stored = parsed.ir.stored_arrays()
        keyed = [(a, parsed.ir.path(a.element) or "") for a in stored.arrays]
    ds = pydicom.dcmread(path)
    order = ">" if ds.file_meta.TransferSyntaxUID == ExplicitVRBigEndian else "<"
    typed, skipped = 0, set()
    for a, key in keyed:
        at = f"{path.name}: {key}[{a.index}]"
        first = [stored.chains[c][0].name for c in a.chains if stored.chains[c]]
        tables = [f"dataset/{0x00281201 + c:08X}" for c in range(3)]
        if key != "dataset/7FE00010" and key not in tables:
            # a Pixel Data in an item, keyed by its sequence: test_dicom_stored.py finds the item
            # pydicom reads and compares its type
            assert a.index is not None, at
            skipped.add(key)
            continue
        # whether or not it has a grid (no fixture's description falls back, which would have none)
        if "source" in first[:1]:
            assert a.stored_type is None, at
            continue
        assert a.stored_type is not None, at
        if key == "dataset/7FE00010":
            want = pixel_dtype(ds)
        else:
            # a lookup table: pydicom reads its entries as integers of the bytes its value has for
            # each, in the transfer syntax's byte order
            c = tables.index(key)
            entries = int(ds[0x00281101 + c].value[0]) or 65536
            size = len(ds[0x00281201 + c].value) / entries
            if size not in (1, 2):
                skipped.add(key)
                continue
            want = np.dtype(f"{order if size == 2 else '|'}u{size:.0f}")
        assert read_dtype(a.stored_type) == want, at
        typed += 1
    return typed, skipped


@pytest.mark.parametrize("path", DICOM, ids=[p.name for p in DICOM])
def test_dicom_stored_types_are_pydicoms(path):
    """The goal of the stored type for DICOM: from the IR alone, every array a reader can decode (its
    chain, where it has a grid, is not the source's own codec) has a stored type, and that type is
    pydicom's dtype of the array, the values unscaled: the Pixel Data's samples, by Bits Allocated
    and Pixel Representation (`pydicom.pixels.utils.pixel_dtype`), 1-bit samples unpacked, in the
    transfer syntax's byte order, which is little-endian for every encapsulated one, as the codecs'
    entries make their samples; a lookup table's entries, as `apply_color_lut` sizes them. An array
    a reader cannot decode has none: HTJ2K frames. JPEG 2000 frames of chroma of half the width,
    which have no grid, have the type of their samples. pydicom refuses a lookup table whose value
    is not one or two bytes an entry; the IR reads its first entries.
    formats/dicom/tests/test_dicom_stored.py decodes each unit by its stored type, against pydicom's
    values, and compares the types of the Pixel Data of items."""
    typed, skipped = against_pydicom(path)
    assert skipped == NOT_COMPARED_HERE.get(path.name, set())
    assert (typed == 0) == (path.name in NO_DICOM_ARRAY_COMPARED)


# the arrays not compared here, by fixture: the lookup tables pydicom refuses, and the Pixel Data of
# items, which test_dicom_stored.py compares
NOT_COMPARED_HERE = {
    "dicom_reconstruction.dcm": {"dataset/00880200"},
}
# the fixtures of which no array is compared: those whose frames a reader cannot decode, HTJ2K's
NO_DICOM_ARRAY_COMPARED = {
    "dicom_htj2k_mono16_bot.dcm",
    "dicom_htj2k_rgb_ict.dcm",
    "dicom_htj2k_rgb_no_transform.dcm",
    "dicom_htj2k_rgb_rct.dcm",
    "dicom_htj2k_signed16.dcm",
}
