"""`refkv.build.stored_array`: an array the IR describes as a Zarr array of the units the source
stores, built with no output of refkv's (the design of d-v-b/refkv#278: a layout is a projection of
the IR). NumPy is the first format whose description a caller reads: its files are presented here
from their stored arrays and headers, and read back against `numpy.load`."""

import base64
import contextlib
import dataclasses
import json
import math
import struct
import zipfile
import zlib
from pathlib import Path
from typing import Any, cast

import astropy.io.fits
import av
import h5py
import netCDF4
import numpy as np
import paths
import pyarrow as pa
import pydicom
import pydicom.encaps
import pytest
import scipy.io
import zarr
import zarr.storage
from test_stored_arrays import numpy_dtype

import refkv.zarr
from refkv.build import Array, Parsed, Ref, Value, Written, read, seal, stored_array, zarr_codecs
from refkv.formats.npy.routines import npy_array_type
from refkv.ir import Kind, Unit
from refkv.ir.stored import Codec, Each, ElementPlace, ExtentPlace, Source, StoredArray, StoredType
from refkv.ir.stored import Value as ParamValue
from refkv.layouts import dump
from refkv.routines.coding import NoCodec

NPY = sorted(p for p in paths.of("npy").fixtures.iterdir() if p.suffix in (".npy", ".npz") and "reject" not in p.name)
NETCDF3 = sorted(p for p in paths.of("netcdf3").fixtures.iterdir() if p.suffix == ".nc" and "reject" not in p.name)
HDF5 = sorted(p for p in paths.of("hdf5").fixtures.iterdir() if p.suffix in (".h5", ".nwb") and "reject" not in p.name)
# h5py's layout classes (H5D_COMPACT, H5D_CONTIGUOUS, H5D_CHUNKED, H5D_VIRTUAL) by the description's names
LAYOUTS = {"compact": 0, "contiguous": 1, "chunked": 2, "virtual": 3}
# h5py's link types (H5L_TYPE_HARD, H5L_TYPE_SOFT, H5L_TYPE_EXTERNAL; h5py.h5l, which has no stubs)
HARD, SOFT, EXTERNAL = 0, 1, 64


def as_stored(parsed: Parsed, *, declared: bool = True) -> Written:
    """A NumPy file's arrays as the source stores them, each one chunk, from the IR's descriptions
    and the headers' declarations, or, where not `declared`, the IR's stored types alone: what a
    layout that asks for no output of refkv's can write."""
    description = parsed.description
    assert description is not None
    position = {a.element: k for k, a in enumerate(parsed.ir.stored_arrays().arrays)}
    out = Written({"zarr.json": dump({"zarr_format": 3, "node_type": "group", "attributes": {}})})
    for entry in description["arrays"]:
        if "deflate" in entry:  # a deflated member: its data lies in what its stream inflates to
            continue
        if not declared:
            out |= stored_array(parsed, position[entry["stored"]]).entries(to=entry["path"])
            continue
        types = npy_array_type(entry["header"])
        array = stored_array(parsed, position[entry["stored"]], types["data_type"], endian=types["endian"],
                             inner_shape=[types["trailing"]] if types["trailing"] else (),
                             fill_value=types["fill_value"])
        out |= array.entries(to=entry["path"])
    return out


def expected(path: Path, name: str) -> np.ndarray:
    """What NumPy reads of the file: its array, at `array`, or the member `name`'s."""
    loaded = np.load(path, allow_pickle=False)
    return loaded if isinstance(loaded, np.ndarray) else loaded[name]


def same_values(got: np.ndarray, want: np.ndarray) -> bool:
    """Whether an array read back holds NumPy's values: as they are, or, for fixed-length bytes,
    which the NumPy profile presents as uint8 with a trailing axis, byte for byte."""
    if got.ndim == want.ndim + 1:  # a trailing axis of an element's bytes
        return got.tobytes() == np.ascontiguousarray(want).tobytes() and got.shape == (*want.shape, want.dtype.itemsize)
    if got.shape != want.shape:
        return False
    if want.dtype.fields is not None:  # a structure: field for field
        return all(same_values(got[name], want[name]) for name in want.dtype.names or ())
    return bool(np.array_equal(got, want.astype(got.dtype), equal_nan=want.dtype.kind in "fc"))


@pytest.mark.parametrize("declared", [True, False], ids=["declared", "stored_type"])
def test_numpy_files_read_from_their_stored_arrays_as_numpy_reads_them(monkeypatch, declared):
    """Every accepted NumPy fixture's stored arrays, each written as a Zarr array of its one unit
    with `stored_array`, of the header's declared type or of the IR's stored type alone, read back
    the values `numpy.load` gives: C and Fortran order, either byte order, fixed-length bytes,
    structures, scalars, arrays of no elements, and the stored members of archives. refkv's own
    output is never made."""
    async def no_output(_self):
        raise AssertionError("refkv's own output was built")

    monkeypatch.setattr(Parsed, "_output_async", no_output)
    seen: dict[str, int] = {}
    for path in NPY:
        with read(path) as parsed:
            assert parsed.profile == "npy"
            description: Any = parsed.description
            presented = [e for e in description["arrays"] if "deflate" not in e]
            store = refkv.zarr.store(seal(as_stored(parsed, declared=declared), [parsed]))
            declared_store = refkv.zarr.store(seal(as_stored(parsed), [parsed]))
        for entry in presented:
            types = npy_array_type(entry["header"])
            array = zarr.open_array(store, path=entry["path"], mode="r", zarr_format=3)
            # the stored type's presentation is the header's: data type, byte order, trailing axis, fill
            want = zarr.open_array(declared_store, path=entry["path"], mode="r", zarr_format=3).metadata
            assert array.metadata.to_dict() == want.to_dict(), f"{path.name}: {entry['path']}"
            assert same_values(np.asarray(array[...]), expected(path, entry["path"])), f"{path.name}: {entry['path']}"
            assert array.shape[:len(types["shape"])] == tuple(types["shape"]), path.name
            codecs = [type(c).__name__ for c in cast("Any", array.metadata).codecs]
            kinds = {"fortran": types["fortran_order"] and len(types["shape"]) > 1,
                     "big-endian": types["endian"] == "big", "bytes": types["trailing"] is not None,
                     "scalar": types["shape"] == [], "empty": 0 in types["shape"],
                     "member": path.suffix == ".npz", "transposed": "TransposeCodec" in codecs}
            for kind, holds in kinds.items():
                seen[kind] = seen.get(kind, 0) + bool(holds)
    assert all(count > 0 for count in seen.values()), seen
    assert seen["transposed"] == seen["fortran"]


def test_a_parsed_numpy_file_describes_what_its_parser_found():
    """`Parsed.description` is the NumPy parser's: the source metadata, and each presented array's
    path, header text and stored array's key; a copy."""
    with read(paths.of("npy").fixtures / "npy_c_float64.npy") as parsed:
        description: Any = parsed.description
        [entry] = description["arrays"]
        assert set(description) == {"own", "arrays"}
        assert description["own"]["kind"] == "npy"
        assert (entry["path"], entry["stored"]) == ("array", parsed.ir.at("header"))
        assert npy_array_type(entry["header"])["data_type"] == "float64"
        description["arrays"].clear()
        again: Any = parsed.description
        assert len(again["arrays"]) == 1


def test_the_empty_chain_has_no_codecs():
    assert zarr_codecs([]) == []


def test_zarr_codecs_leave_out_the_value_codecs_a_chain_begins_with():
    """The Zarr codecs of a chain that begins with a value codec are its other codecs': the chunks decode
    to the elements the source stores."""
    scale = Codec("scale_offset", {"intercept": ParamValue(32768),
                                   "output": ParamValue({"kind": "int", "bits": 16, "signed": False, "order": "big"})})
    assert zarr_codecs([scale]) == []
    assert zarr_codecs([scale, Codec("gzip", {})]) == [{"name": "numcodecs.gzip", "configuration": {}}]


def test_npy_array_type_refuses_a_descr_the_profile_does_not_present():
    with pytest.raises(NoCodec):
        npy_array_type("{'descr': '|O', 'fortran_order': False, 'shape': (2,), }")


def test_npy_array_type_refuses_text_that_is_no_header():
    with pytest.raises(ValueError, match="not an NPY header"):
        npy_array_type("not a header")


def test_stored_array_refuses_a_position_the_ir_does_not_describe():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed, pytest.raises(ValueError, match="no stored array 7"):
        stored_array(parsed, 7, "float64")


def test_stored_array_refuses_an_array_whose_storage_the_ir_does_not_model():
    """An object array's member is described with no grid: there are no units to write."""
    for path in NPY:
        with read(path) as parsed:
            ungridded = [k for k, a in enumerate(parsed.ir.stored_arrays().arrays) if a.grid is None]
            if ungridded:
                with pytest.raises(ValueError, match="does not model this array's storage"):
                    stored_array(parsed, ungridded[0], "uint8")
                return
    pytest.fail("no fixture has an array with no grid")


def test_hdf5_sparse_arrays_read_the_fill_their_source_gives():
    """Datasets whose unallocated chunks hold a fill value of 2^60 bytes and more, which the HDF5 file
    holds (a place, not a value): written with `stored_array`'s default, they read as h5py reads them."""
    path = paths.of("hdf5").fixtures / "hdf5_big_fills.h5"
    with read(path) as parsed:
        description: Any = parsed.description
        out = Written({"zarr.json": dump({"zarr_format": 3, "node_type": "group", "attributes": {}})})
        names = {}
        for k, a in enumerate(parsed.ir.stored_arrays().arrays):
            name = "/".join(description["objects"][int((a.path or "").split("/")[1])]["segments"])
            if name in ("int64", "enum_u64"):
                out |= stored_array(parsed, k).entries(to=name)
                names[name] = k
        store = refkv.zarr.store(seal(out, [parsed]))
    assert set(names) == {"int64", "enum_u64"}
    with h5py.File(path) as f:
        for name in names:
            want = f[name][...]
            assert int(want[-1]) not in (0, int(want[0]))  # the fill, not a written value or zero
            assert np.asarray(zarr.open_array(store, path=name, mode="r", zarr_format=3)[...]).tolist() == want.tolist()


def test_stored_array_refuses_a_fill_value_of_another_type_without_fill_value():
    """A compound dataset's fill: the default decodes only a number's or a truth value's."""
    path = paths.of("hdf5").fixtures / "hdf5_big_fills.h5"
    with read(path) as parsed:
        description: Any = parsed.description
        (k,) = [k for k, a in enumerate(parsed.ir.stored_arrays().arrays)
                if description["objects"][int((a.path or "").split("/")[1])]["segments"] == ["compound"]]
        with pytest.raises(ValueError, match=r"a fill value of type .*, which the caller gives as fill_value"):
            stored_array(parsed, k)


def _whole_byte_arrays(parsed: Parsed) -> list[int]:
    """The positions of the arrays `stored_array` writes, but for their type."""
    return [k for k, a in enumerate(parsed.ir.stored_arrays().arrays)
            if a.grid is not None and a.shape is not None and a.item_bits and not a.item_bits % 8
            and len(a.chains) == 1]


def test_stored_array_refuses_an_array_of_no_stored_type_without_a_data_type():
    """A netCDF3 variable, which the netCDF3 profile gives no stored type yet."""
    with read(NETCDF3[0]) as parsed:
        untyped = [k for k in _whole_byte_arrays(parsed) if parsed.ir.stored_arrays().arrays[k].stored_type is None]
        with pytest.raises(ValueError, match="it has no stored type, so the caller gives its data type"):
            stored_array(parsed, untyped[0])


def test_stored_array_refuses_a_stored_type_the_convention_presents_no_data_type_of():
    """An HDF5 compound whose members are not packed: refkv's convention presents no Zarr data type of it."""
    with read(paths.of("hdf5").fixtures / "hdf5_compounds.h5") as parsed:
        arrays = parsed.ir.stored_arrays().arrays
        compound = [k for k in _whole_byte_arrays(parsed) if arrays[k].stored_type is not None
                    and "packed" in _presented_problem(parsed, k)]
        with pytest.raises(ValueError, match=r"presents no data type of its stored type: the member .* is not packed"):
            stored_array(parsed, compound[0])


def _presented_problem(parsed: Parsed, k: int) -> str:
    try:
        parsed.ir.presented_type(k)
    except ValueError as e:
        return str(e)
    return ""


def test_stored_array_refuses_elements_that_are_not_whole_bytes():
    with read(paths.of("tiff").fixtures / "bilevel_tiled.tif") as parsed:
        bits = [k for k, a in enumerate(parsed.ir.stored_arrays().arrays) if a.item_bits == 1]
        with pytest.raises(ValueError, match="not whole bytes"):
            stored_array(parsed, bits[0], "bool")


def value_bytes(parsed: Parsed, value: Value) -> bytes:
    """The bytes a value reads: each part's, in order."""
    return b"".join(parsed.bytes((p.source, p.offset, p.length)) if isinstance(p, Ref) else cast("Any", p).data
                    for p in value.parts)


def units_of(parsed: Parsed) -> list[Unit]:
    """The units of every array the IR describes, in the chunk map's order."""
    stored = parsed.ir.stored_arrays()
    return [u for k, a in enumerate(stored.arrays) if a.grid is not None for u in parsed.ir.units(k)]


def nd2_frame(data: bytes, j: int) -> int:
    """Where frame `j`'s pixels begin in an ND2 file: its chunk `ImageDataSeq|j!` (a header of the
    magic, the name's length and the data's, then the name), past the data's 8-byte timestamp."""
    name = data.index(b"ImageDataSeq|%d!" % j)
    _, name_length, _ = struct.unpack("<IIQ", data[name - 16:name])
    return name + name_length + 8


def test_a_unit_is_the_bytes_that_hold_it():
    """`Parsed.unit` places every kind of row of the chunk map where another reader of the format
    finds its bytes: a DICOM frame in a run's member (pydicom), a row of a padded ND2 frame, a
    range of a run's member (the file's own chunk records), an H5J channel's stream, a struct (h5py),
    a FITS heap, a range of a struct (astropy), MP4 video samples, aliases among them, one past its
    target's extent (ffmpeg), a DICOM frame's fragments, ranges of the file (pydicom), and a Zarr v2
    chunk, an object of a store (the file). A row of an element alone, a
    data element or an alias within its target's extent, is what `Parsed.reference` gives it, its
    recipe applied."""
    seen: dict[str, int] = {}
    for name in ("dicom_explicit_signed16_frames.dcm", "dicom_rgb_planar.dcm"):
        path = paths.of("dicom").fixtures / name
        ds = pydicom.dcmread(path)
        frame = ds.Rows * ds.Columns * ds.SamplesPerPixel * ds.BitsAllocated // 8
        with read(path) as parsed:
            units = units_of(parsed)
            assert [u.member for u in units] == list(range(int(ds.NumberOfFrames)))
            for j, u in enumerate(units):
                assert value_bytes(parsed, parsed.unit(u)) == ds.PixelData[j * frame:(j + 1) * frame], (name, j)
                seen["run member"] = seen.get("run member", 0) + 1
    path = paths.of("nd2").fixtures / "nd2_padded_rgb.nd2"
    data = path.read_bytes()
    with read(path) as parsed:
        attributes = cast("Any", parsed.description)["attributes"]
        row = attributes["uiWidth"] * attributes["uiComp"]
        for u in units_of(parsed):
            assert u.member is not None
            assert u.range is not None
            frame, y = u.coords[0], u.coords[1]
            at = nd2_frame(data, frame) + y * attributes["uiWidthBytes"]
            assert value_bytes(parsed, parsed.unit(u)) == data[at:at + row], u
            seen["run member and range"] = seen.get("run member and range", 0) + 1
    path = paths.of("h5j").fixtures / "h5j_8bit.h5j"
    with read(path) as parsed, h5py.File(path) as f:
        [u] = [u for u in units_of(parsed) if parsed.ir.kind(cast("int", u.element)) == Kind.STRUCT]
        assert value_bytes(parsed, parsed.unit(u)) == f["Channels/Channel_0"][()].tobytes()
        seen["struct"] = 1
    path = paths.of("fits").fixtures / "fits_comp_gzip1.fits"
    with read(path) as parsed, astropy.io.fits.open(path, disable_image_compression=True) as opened:
        hdus = cast("Any", opened)
        header = hdus[1].header
        heap = hdus.fileinfo(1)["datLoc"] + header.get("THEAP", header["NAXIS1"] * header["NAXIS2"])
        [u] = [u for u in units_of(parsed) if u.range is not None and u.element is not None
               and parsed.ir.kind(u.element) == Kind.STRUCT]
        assert value_bytes(parsed, parsed.unit(u)) == path.read_bytes()[heap:heap + header["PCOUNT"]]
        seen["range of a struct"] = 1
    path = paths.of("mp4").fixtures / "mov_h264_pcm_odd_size.mov"
    with av.open(str(path)) as container:
        packets = [bytes(p) for p in container.demux(container.streams.video[0]) if p.size]
    with read(path) as parsed:
        stored = parsed.ir.stored_arrays()
        for k, a in enumerate(stored.arrays):
            units = parsed.ir.units(k) if a.grid is not None else []
            aliases = [u for u in units if u.element is not None and parsed.ir.kind(u.element) == Kind.ALIAS]
            if aliases:
                assert [value_bytes(parsed, parsed.unit(u)) for u in units] == packets, a.path
                past = [u for u in aliases if sum(parsed.ir.extent(cast("int", u.element)))
                        > sum(parsed.ir.extent(parsed.ir.target(cast("int", u.element))))]
                seen["an alias past its target"] = seen.get("an alias past its target", 0) + len(past)
    path = paths.of("dicom").fixtures / "dicom_jpeg_rgb_fragments_bot.dcm"
    ds = pydicom.dcmread(path)
    want = list(pydicom.encaps.generate_frames(ds.PixelData, number_of_frames=int(ds.NumberOfFrames)))
    with read(path) as parsed:
        units = units_of(parsed)
        assert all(u.ranges is not None for u in units)
        assert [value_bytes(parsed, parsed.unit(u)) for u in units] == want
        seen["ranges of the file"] = len(units)
    store = paths.of("zarr2").fixtures / "zarr2_codecs"
    with read(store) as parsed:
        for u in units_of(parsed):
            [(key, _, _)] = cast("Any", u.ranges)
            assert value_bytes(parsed, parsed.unit(u)) == (store / key).read_bytes()  # a chunk is a whole object
            seen["ranges of a store's object"] = seen.get("ranges of a store's object", 0) + 1
    for path in (paths.of("tiff").fixtures / "edge_shared_tables.tif", paths.of("czi").fixtures / "czi_bgr24_raw.czi"):
        with read(path) as parsed:
            for u in units_of(parsed):
                if u.element is not None and u.member is None and u.range is None:
                    assert parsed.unit(u) == parsed.reference(u.element), (path.name, u)
                    seen[Kind(parsed.ir.kind(u.element)).name] = 1
    assert {"run member", "run member and range", "struct", "range of a struct", "an alias past its target",
            "ranges of the file", "ranges of a store's object", "ALIAS", "DATA"} <= seen.keys(), seen
    assert all(count > 0 for count in seen.values()), seen


def test_stored_array_places_units_in_the_members_of_a_run():
    """A DICOM file's frames fold into a run, each unit a member: read back, the array is the
    frames pydicom reads."""
    path = paths.of("dicom").fixtures / "dicom_explicit_signed16_frames.dcm"
    with read(path) as parsed:
        [k] = [k for k, a in enumerate(parsed.ir.stored_arrays().arrays) if a.grid is not None]
        assert all(u.member is not None for u in parsed.ir.units(k))
        array = stored_array(parsed, k, "int16", endian="little")
        out = Written({"zarr.json": dump({"zarr_format": 3, "node_type": "group", "attributes": {}})})
        store = refkv.zarr.store(seal(out | array.entries(to="frames"), [parsed]))
    got = np.asarray(zarr.open_array(store, path="frames", mode="r", zarr_format=3)[...])
    assert np.array_equal(got, pydicom.dcmread(path).pixel_array)


def test_unit_refuses_a_unit_in_a_derived_space():
    with read(paths.of("npy").fixtures / "npz_compressed.npz") as parsed:
        [u, *_] = units_of(parsed)
        with pytest.raises(ValueError, match="lies in what 'entries/0/data' decodes to"):
            parsed.unit(u)


def test_unit_refuses_a_unit_whose_element_is_derived():
    with read(paths.of("npy").fixtures / "npz_compressed.npz") as parsed:
        stream = parsed.ir.index("entries/0/data")
        with pytest.raises(ValueError, match="is 'entries/0/data', derived"):
            parsed.unit(Unit((0,), stream, None, None, None, None, None))


def test_unit_refuses_a_unit_of_no_element_and_no_ranges():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed, \
            pytest.raises(ValueError, match="names neither an element nor ranges"):
        parsed.unit(Unit((0,), None, None, None, None, None, None))


def test_unit_refuses_a_member_of_an_element_in_no_run():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed:
        [u] = units_of(parsed)
        with pytest.raises(ValueError, match="is in no run"):
            parsed.unit(dataclasses.replace(u, member=1))


def test_unit_refuses_a_member_past_its_runs_count():
    with read(paths.of("dicom").fixtures / "dicom_explicit_signed16_frames.dcm") as parsed:
        u = units_of(parsed)[0]
        with pytest.raises(ValueError, match="is in member 4 of a run of 4"):
            parsed.unit(dataclasses.replace(u, member=4))


def test_unit_refuses_a_unit_in_a_run_without_its_member():
    with read(paths.of("nd2").fixtures / "nd2_compressed_positions.nd2") as parsed:
        u = units_of(parsed)[0]
        assert parsed.ir.run(cast("int", u.element)) is None  # below the run's root, in its subtree
        with pytest.raises(ValueError, match="'frames/0/pixels', in the run 'frames/0', without its member"):
            parsed.unit(dataclasses.replace(u, member=None))


def test_unit_refuses_a_range_past_its_objects_size():
    store = paths.of("zarr2").fixtures / "zarr2_codecs"
    with read(store) as parsed:
        [(key, _, _)] = cast("Any", units_of(parsed)[0].ranges)
        size = (store / key).stat().st_size
        with pytest.raises(ValueError, match=f"which is not within the {size} bytes of its source"):
            parsed.unit(Unit((0,), None, None, None, ((key, 1, size),), None, None))


def test_unit_refuses_a_range_past_its_elements_extent():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed:
        [u] = units_of(parsed)
        length = parsed.ir.extent(cast("int", u.element))[1]
        with pytest.raises(ValueError, match=f"which is not within its {length} bytes"):
            parsed.unit(dataclasses.replace(u, range=(1, length)))


def test_unit_refuses_an_alias_with_no_extent_of_its_own():
    with read(paths.of("tiff").fixtures / "edge_pointer_list.tif") as parsed:
        alias = parsed.ir.index("ifds/0/ifd_50001/70")
        with pytest.raises(ValueError, match="an alias of 'ifds/1' with no extent of its own"):
            parsed.unit(Unit((0,), alias, None, None, None, None, None))


def test_unit_refuses_an_element_past_its_sources_size():
    """The IR's check bounds every extent but an alias's: a source shorter than an alias's extent
    is refused."""
    with read(paths.of("mp4").fixtures / "mov_h264_pcm_odd_size.mov") as parsed:
        alias = parsed.ir.index("samples/0/10")
        start, length = parsed.ir.extent(alias)
        parsed.sources = (dataclasses.replace(parsed.sources[0], size=start + length - 1),)
        with pytest.raises(ValueError, match=f"which is not within the {start + length - 1} bytes of its source"):
            parsed.unit(Unit((0,), alias, None, None, None, None, None))


def test_unit_refuses_a_range_of_an_object_the_run_did_not_list():
    with read(paths.of("zarr2").fixtures / "zarr2_codecs") as parsed, \
            pytest.raises(ValueError, match=r"the object 'nothing/0\.0' is not among the sources"):
        parsed.unit(Unit((0,), None, None, None, (("nothing/0.0", 0, 1),), None, None))


def ref_bytes(parsed: Parsed, ref: Ref) -> bytes:
    """The bytes of a range of a source."""
    return parsed.bytes((ref.source, ref.offset, ref.length))


def test_a_place_is_the_bytes_that_hold_it():
    """`Parsed.place` reads a place's bytes where the file holds them, no recipe applied: an
    element whole (`span`'s), a DICOM frame in a run's member and a range of one (by its declared
    size, pydicom), a derived element (`encoded`'s), an alias by its own extent, past its target's,
    a range of the parsed source or of an object of a store, and declarations in a store's objects
    (the files)."""
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed:
        e = cast("int", units_of(parsed)[0].element)
        assert parsed.place(ElementPlace(e, None, None)) == parsed.span(e)
        assert ref_bytes(parsed, parsed.place(ExtentPlace(None, 0, 6))) == b"\x93NUMPY"
        assert parsed.key_of(0) is None
    with read(paths.of("mp4").fixtures / "mov_h264_pcm_odd_size.mov") as parsed:
        alias = parsed.ir.index("samples/0/10")
        start, length = parsed.ir.extent(alias)
        assert start + length > sum(parsed.ir.extent(parsed.ir.target(alias)))
        assert parsed.place(ElementPlace(alias, None, None)) == Ref(parsed, 0, start, length)
    path = paths.of("dicom").fixtures / "dicom_explicit_signed16_frames.dcm"
    ds = pydicom.dcmread(path)
    frame = ds.Rows * ds.Columns * ds.SamplesPerPixel * ds.BitsAllocated // 8
    with read(path) as parsed:
        e = cast("int", units_of(parsed)[0].element)
        frames = [ref_bytes(parsed, parsed.place(ElementPlace(e, j, None))) for j in range(int(ds.NumberOfFrames))]
        assert frames == [ds.PixelData[j * frame:(j + 1) * frame] for j in range(int(ds.NumberOfFrames))]
        assert ref_bytes(parsed, parsed.place(ElementPlace(e, 1, (2, 3)))) == ds.PixelData[frame + 2:frame + 5]
    with read(paths.of("npy").fixtures / "npz_compressed.npz") as parsed:
        stream = parsed.ir.index("entries/0/data")
        assert parsed.place(ElementPlace(stream, None, None)) == parsed.encoded(stream)
    store = paths.of("zarr2").fixtures / "zarr2_codecs"
    with read(store) as parsed:
        [(key, _, _)] = cast("Any", units_of(parsed)[0].ranges)
        held = parsed.place(ExtentPlace(key, 1, 3))
        assert parsed.key_of(held.source) == key
        assert ref_bytes(parsed, held) == (store / key).read_bytes()[1:4]
    store = paths.of("safetensors").fixtures / "st_store_mixed"
    with read(store) as parsed:
        declared = [d for a in parsed.ir.stored_arrays().arrays for d in a.declarations]
        keys = {e: key for key, e in zip([k for k, _, _ in parsed.ir.object_bases()],
                                          [i for i in range(len(parsed.ir)) if parsed.ir.kind(i) == Kind.OBJECT],
                                          strict=True)}
        assert len({parsed.place(d).source for d in declared}) > 1
        for d in declared:
            assert isinstance(d, ElementPlace)
            assert d.range is not None
            start = parsed.ir.extent(d.element)[0] + d.range[0]
            # the key the IR gives the object above the element
            at = d.element
            while at not in keys:
                at = parsed.ir.parent(at)
            assert ref_bytes(parsed, parsed.place(d)) == (store / keys[at]).read_bytes()[start:start + d.range[1]]


def test_place_refuses_an_element_in_a_derived_space():
    with read(paths.of("npy").fixtures / "npz_compressed.npz") as parsed:
        e = cast("int", units_of(parsed)[0].element)
        with pytest.raises(ValueError, match="lies in what 'entries/0/data' decodes to"):
            parsed.place(ElementPlace(e, None, None))


def test_place_refuses_a_member_of_an_element_in_no_run():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed:
        e = cast("int", units_of(parsed)[0].element)
        with pytest.raises(ValueError, match="is in no run"):
            parsed.place(ElementPlace(e, 1, None))


def test_place_refuses_a_member_past_its_runs_count():
    with read(paths.of("dicom").fixtures / "dicom_explicit_signed16_frames.dcm") as parsed:
        e = cast("int", units_of(parsed)[0].element)
        with pytest.raises(ValueError, match="is in member 4 of a run of 4"):
            parsed.place(ElementPlace(e, 4, None))


def test_place_refuses_an_element_in_a_run_without_its_member():
    with read(paths.of("nd2").fixtures / "nd2_compressed_positions.nd2") as parsed:
        e = cast("int", units_of(parsed)[0].element)
        assert parsed.ir.run(e) is None  # below the run's root, in its subtree
        with pytest.raises(ValueError, match="'frames/0/pixels', in the run 'frames/0', without its member"):
            parsed.place(ElementPlace(e, None, None))


def test_place_refuses_a_null_key_in_a_stores_ir():
    with read(paths.of("zarr2").fixtures / "zarr2_codecs") as parsed, \
            pytest.raises(ValueError, match=r"names the parsed source \(a null key\) in a store's IR"):
        parsed.place(ExtentPlace(None, 0, 4))


def test_place_refuses_a_range_past_its_objects_size():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed:
        size = cast("int", parsed.sources[0].size)
        with pytest.raises(ValueError, match=f"which is not within the {size} bytes of its source"):
            parsed.place(ExtentPlace(None, 1, size))


def test_place_refuses_a_range_past_its_elements_extent():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed:
        e = cast("int", units_of(parsed)[0].element)
        length = parsed.ir.extent(e)[1]
        with pytest.raises(ValueError, match=f"which is not within its {length} bytes"):
            parsed.place(ElementPlace(e, None, (1, length)))


def test_place_refuses_an_alias_with_no_extent_of_its_own():
    with read(paths.of("tiff").fixtures / "edge_pointer_list.tif") as parsed:
        alias = parsed.ir.index("ifds/0/ifd_50001/70")
        with pytest.raises(ValueError, match="an alias of 'ifds/1' with no extent of its own"):
            parsed.place(ElementPlace(alias, None, None))


def test_place_refuses_an_element_past_its_sources_size():
    with read(paths.of("mp4").fixtures / "mov_h264_pcm_odd_size.mov") as parsed:
        alias = parsed.ir.index("samples/0/10")
        start, length = parsed.ir.extent(alias)
        parsed.sources = (dataclasses.replace(parsed.sources[0], size=start + length - 1),)
        with pytest.raises(ValueError, match=f"which is not within the {start + length - 1} bytes of its source"):
            parsed.place(ElementPlace(alias, None, None))


def test_place_refuses_a_range_of_an_object_the_run_did_not_list():
    with read(paths.of("zarr2").fixtures / "zarr2_codecs") as parsed, \
            pytest.raises(ValueError, match=r"the object 'nothing/0\.0' is not among the sources"):
        parsed.place(ExtentPlace("nothing/0.0", 0, 1))


def test_key_of_refuses_a_source_the_input_does_not_have():
    with read(paths.fixture("npy/npy_c_float64.npy")) as parsed, pytest.raises(KeyError, match="no source 1"):
        parsed.key_of(1)


def test_stored_array_refuses_a_chain_it_has_no_codecs_for():
    """HDF5's Fletcher-32 checksum, which numcodecs does not frame as HDF5 does."""
    with read(paths.of("hdf5").fixtures / "hdf5_filters.h5") as parsed:
        stored = parsed.ir.stored_arrays()
        encoded = [k for k, a in enumerate(stored.arrays)
                   if a.grid is not None and [c.name for c in stored.chains[a.chains[0]]] == ["h5_fletcher32"]]
        with pytest.raises(ValueError, match="no Zarr codec yet for the IR's codec h5_fletcher32"):
            stored_array(parsed, encoded[0], "uint32")


def test_zarr_codecs_refuses_a_source_codec_that_takes_an_array():
    """A Zarr v2 filter (numcodecs' Delta) takes the array's elements, not bytes: it cannot follow
    `bytes`."""
    delta = Codec("source", {"format": ParamValue("zarr2"), "id": ParamValue("delta"),
                             "parameters": ParamValue({"dtype": "<i4"})})
    with pytest.raises(ValueError, match="no Zarr codec after bytes for the source codec 'delta' of 'zarr2'"):
        zarr_codecs([delta])


def test_zarr_codecs_refuses_a_shuffle_whose_element_size_lies_in_the_source():
    shuffle = Codec("shuffle", {"element_size": Source(ElementPlace(3, None, None))})
    with pytest.raises(ValueError, match="no Zarr codec yet for the IR's codec shuffle"):
        zarr_codecs([shuffle])


def test_a_deflated_members_stream_is_the_bytes_its_elements_are_derived_from():
    """A deflated `.npz` member's header and data are elements of what its stream inflates to:
    the description keys its stored array, whose one unit is the `data` element there, and
    `Parsed.encoded` gives the stream, which inflates to the preamble, the header and the data."""
    path = paths.of("npy").fixtures / "npz_compressed.npz"
    with read(path) as parsed:
        description: Any = parsed.description
        position = {a.element: k for k, a in enumerate(parsed.ir.stored_arrays().arrays)}
        seen = 0
        for entry in description["arrays"]:
            header = entry["stored"]
            stream = parsed.ir.space(header)
            assert stream != 0
            ref = parsed.encoded(stream)
            inflated = zlib.decompress(parsed.bytes((ref.source, ref.offset, ref.length)), wbits=-15)
            assert len(inflated) == entry["deflate"]["size"]
            assert zlib.crc32(inflated) == entry["deflate"]["crc"]
            start, length = parsed.ir.extent(header)
            assert inflated[start:start + length].decode("latin-1") == entry["header"]
            want = expected(path, entry["path"])
            units = parsed.ir.units(position[header])
            if not want.size:  # an array of no elements has no data, and no unit
                assert units == []
                assert start + length == len(inflated)
                continue
            [unit] = units
            assert unit.element is not None
            assert parsed.ir.space(unit.element) == stream
            start, length = parsed.ir.extent(unit.element)
            # the data ends the stream, in the order it is stored in
            assert (start + length, inflated[start:]) == (len(inflated), want.tobytes("A"))
            seen += 1
        assert seen >= 2


def test_stored_array_refuses_a_unit_in_a_derived_space():
    with read(paths.of("npy").fixtures / "npz_compressed.npz") as parsed, \
            pytest.raises(ValueError, match="lies in what 'entries/0/data' decodes to"):
        stored_array(parsed, 0, "float64", endian="little")


def test_encoded_refuses_an_element_that_is_not_derived():
    with read(paths.of("npy").fixtures / "npz_compressed.npz") as parsed, \
            pytest.raises(ValueError, match="'entries/0/data/header' is not an element derived from bytes"):
        parsed.encoded(parsed.ir.index("entries/0/data/header"))


def test_a_parsed_fits_file_describes_its_hdus_as_their_headers_declare_them():
    """`Parsed.description` of a FITS file holds each HDU as its header gives it, with none of the
    output's decisions: its index, kind, `BITPIX` and `NAXISn` as astropy reads them, and the IR
    element of its header, which keys its stored arrays."""
    astropy_fits = pytest.importorskip("astropy.io.fits")
    path = paths.of("fits").fixtures / "fits_mef_sci_err_dq.fits"
    with read(path) as parsed, astropy_fits.open(path) as hdul:
        description: Any = parsed.description
        assert set(description) == {"hdus"}
        assert len(description["hdus"]) == len(hdul)
        keys = {a.element for a in parsed.ir.stored_arrays().arrays}
        for i, (h, theirs) in enumerate(zip(description["hdus"], hdul, strict=True)):
            assert "data_type" not in h
            assert h["index"] == i
            assert h["bitpix"] == theirs.header["BITPIX"]
            assert h["naxis"] == [theirs.header[f"NAXIS{n}"] for n in range(1, theirs.header["NAXIS"] + 1)]
            header = h["elements"]["header"]
            assert parsed.ir.path(header) == f"hdus/{i}/header"
            assert (header in keys) == (h["kind"] != "empty")


def h5py_name(segment: Any) -> str:
    """A link name of the description (a text value) as h5py gives it: a name that is not UTF-8,
    `{"latin1": ...}`, decoded with its bytes kept as surrogates."""
    if isinstance(segment, str):
        return segment
    return segment["latin1"].encode("latin-1").decode("utf-8", "surrogateescape")


def h5py_objects(f: h5py.File) -> dict[str, Any]:
    """Each object of an HDF5 file h5py reaches by hard links, once, at the path its visit gives
    (in ascending order of link names, as the canonical path), by that path, a name that is not
    UTF-8 with its bytes kept as surrogates; the root at the empty path."""
    out: dict[str, Any] = {"": f}

    def visit(name: str | bytes, obj: Any) -> None:
        out.setdefault(name.decode("utf-8", "surrogateescape") if isinstance(name, bytes) else name, obj)

    f.visititems(visit)
    return out


def test_an_hdf5_files_description_is_what_h5py_reads():
    """Every accepted HDF5 fixture read as a file: the description's objects are those h5py
    reaches, each of its kind; a group's links h5py's; an attribute's names and shapes h5py's; a
    dataset's dataspace, layout, chunk shape, filters, fill value and dimension scales h5py's, and a
    dataset of strings or references its elements, read from the spans and paths given."""
    seen = dict.fromkeys(("described", "soft", "filters", "fill", "strings", "references", "scales"), 0)
    for path in HDF5:
        with read(path) as parsed:
            description: Any = parsed.description
        assert description is not None, path.name
        if "files" in description:
            # a file that names siblings (its external links and data) is read as a store, whose
            # description holds each file's by key: the named file's is the one h5py reads
            description = description["files"][description["named_key"]]
        seen["described"] += 1
        data = path.read_bytes()
        with h5py.File(path, "r") as f:
            objects = h5py_objects(f)
            described = {"/".join(map(h5py_name, o["segments"])): o for o in description["objects"]}
            assert described.keys() == objects.keys(), path.name
            for key, o in described.items():
                at = f"{path.name}: /{key}"
                obj = objects[key]
                kind = ("group" if isinstance(obj, h5py.Group) else
                        "dataset" if isinstance(obj, h5py.Dataset) else "named_datatype")
                assert o["kind"] == kind, at
                attrs = {a["name"]: a for a in o["attributes"]}
                assert sorted(attrs, key=str.encode) == [a["name"] for a in o["attributes"]], at
                assert attrs.keys() == set(obj.attrs.keys()), at
                for name, a in attrs.items():
                    if "dims" in a:
                        shape = obj.attrs.get_id(name).shape
                        assert a["dims"] == (None if shape is None else list(shape)), f"{at} {name}"
                if kind == "group":
                    for link in o["links"]:
                        # h5py's low-level links, which take a name that is not UTF-8
                        name = h5py_name(link["name"]).encode("utf-8", "surrogateescape")
                        kind = obj.id.links.get_info(name).type
                        if "soft" in link:
                            assert kind == SOFT, at
                            assert obj.id.links.get_val(name).decode() == link["soft"], at
                            seen["soft"] += 1
                        elif "hard" in link:
                            assert kind == HARD, at
                        else:
                            assert kind == link["type"] == EXTERNAL, at
                            file, target = (v.decode() for v in obj.id.links.get_val(name))
                            assert (file, target) == (link["file"], link["path"]), at
                    continue
                if kind != "dataset":
                    continue
                plist = obj.id.get_create_plist()
                # a null dataspace (h5py's shape None) has no dimensions, and the layout `null`
                assert o["dims"] == ([] if obj.shape is None else list(obj.shape)), at
                if obj.shape is None:
                    assert o["layout"] == "null", at
                    continue
                assert LAYOUTS[o["layout"]] == plist.get_layout(), at
                assert o.get("chunk") == (None if obj.chunks is None else list(obj.chunks)), at
                filters = [plist.get_filter(k)[:3:2] for k in range(plist.get_nfilters())]
                assert [(f["id"], tuple(f["values"])) for f in o["filters"]] == filters, at
                seen["filters"] += bool(filters)
                if "fill" in o and obj.dtype.kind in "iufb" and not obj.dtype.fields:
                    want = np.zeros((), obj.dtype)
                    plist.get_fill_value(want)
                    assert bytes.fromhex(o["fill"]) == want.tobytes(), at
                    seen["fill"] += 1
                if obj.attrs.get("CLASS") == b"DIMENSION_SCALE":
                    assert o["dimension_scale"]["CLASS"] == "DIMENSION_SCALE", at
                    seen["scales"] += 1
                scales = o.get("dimension_list", {}).get("scales")
                if scales is not None:
                    assert [len(s) for s in scales] == [len(d) for d in obj.dims], at
                values = o.get("values", {})
                if "spans" in values:
                    spans = values["spans"]
                    texts = [data[a:a + n].decode() for a, n in zip(spans[::2], spans[1::2], strict=True)]
                    elements = np.asarray(obj[()], dtype=object).reshape(-1)
                    assert texts == [t.decode() if isinstance(t, bytes) else t for t in elements], at
                    assert values["count"] == obj.size, at
                    seen["strings"] += 1
                if "paths" in values:
                    refs = np.asarray(obj[()], dtype=object).reshape(-1)
                    assert len(values["paths"]) == len(refs), at
                    for p, r in zip(values["paths"], refs, strict=True):
                        # the canonical path (formats/hdf5/spec.md §2.2
                        # <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>) is
                        # one of the object's paths, not always the one h5py names, of an object
                        # with several hard links
                        assert (f[p] == f[r]) if r else p == "", at
                    seen["references"] += 1
    assert all(seen.values()), seen
    assert seen["described"] >= 18, seen


def test_a_parsed_hdf5_file_describes_every_object_and_no_decision():
    """`Parsed.description` of an HDF5 file holds its objects and none of the hierarchy's
    decisions: an object the hierarchy does not present is described as any other, and no array
    has a Zarr data type."""
    with read(paths.of("hdf5").fixtures / "hdf5_netcdf4.h5") as parsed:
        description: Any = parsed.description
        assert set(description) == {"superblock", "user_block", "objects"}
        hidden = [o for o in description["objects"]
                  if o.get("dimension_scale", {}).get("NAME", "").startswith("This is a netCDF dimension")]
        assert hidden
        assert all(o["kind"] == "dataset" and "storage" in o for o in hidden)
        assert not any("data_type" in o or "codecs" in o for o in description["objects"])


# a netCDF3 type by the dtype netCDF4-python reads it as, and by scipy's typecode
NC_DTYPES = {"|S1": "NC_CHAR", "int8": "NC_BYTE", "int16": "NC_SHORT", "int32": "NC_INT", "float32": "NC_FLOAT",
             "float64": "NC_DOUBLE", "uint8": "NC_UBYTE", "uint16": "NC_USHORT", "uint32": "NC_UINT",
             "int64": "NC_INT64", "uint64": "NC_UINT64"}
NC_TYPECODES = {"c": "NC_CHAR", "b": "NC_BYTE", "h": "NC_SHORT", "i": "NC_INT", "f": "NC_FLOAT", "d": "NC_DOUBLE"}
NC_VERSIONS = {"NETCDF3_CLASSIC": 1, "NETCDF3_64BIT_OFFSET": 2, "NETCDF3_64BIT_DATA": 5}


class HeaderOrder(scipy.io.netcdf_file):
    """scipy's reader, keeping each variable's name, typecode, `vsize` and `begin` in the header's
    order, duplicates included (its `variables` keeps one per name, and not `begin`)."""

    def _read_var(self) -> Any:
        name, dimensions, shape, attributes, typecode, size, dtype, begin, vsize = cast("Any", super())._read_var()
        self.__dict__.setdefault("in_order", []).append((name, typecode, vsize, begin))
        return name, dimensions, shape, attributes, typecode, size, dtype, begin, vsize


def latin1(text: Any) -> str:
    """A description's text value as scipy reads a name: its bytes as ISO 8859-1."""
    return text["latin1"] if isinstance(text, dict) else text.encode().decode("latin1")


def as_netcdf4(value: Any) -> Any:
    """A description's attribute value as netCDF4-python reads it: text that is not UTF-8 (a
    `{"latin1": T}` text value) with what UTF-8 does not decode replaced."""
    return value["latin1"].encode("latin1").decode(errors="replace") if isinstance(value, dict) else value


def netcdf4_value(value: Any) -> Any:
    """A netCDF4-python attribute's value as the description gives it: text as is, a number exact,
    a float's NaN and infinities as the Zarr v3 fill value's text, one value alone."""
    if isinstance(value, str):
        return value
    a = np.asarray(value)
    out = ["NaN" if math.isnan(x) else "Infinity" if x == math.inf else "-Infinity" if x == -math.inf else x
           for x in a.ravel().tolist()] if a.dtype.kind == "f" else a.ravel().tolist()
    return out[0] if a.ndim == 0 or a.size == 1 else out


def test_a_netcdf3_files_description_is_what_netcdf_c_and_scipy_read():
    """Every accepted netCDF3 fixture: the description's version, dimensions and variables (their
    names, dimensions, types, shapes, record or not) and attributes (their names, types and values)
    are what netCDF-C reads through netCDF4-python, where it reads the file (not a name that is not
    UTF-8, nor a streamed record count); and its record count, variables' names, types, `vsize` and
    `begin` are what scipy reads, where it opens the file (CDF-1 and CDF-2, not streamed)."""
    seen = dict.fromkeys(("netcdf4", "scipy", "records", "attributes"), 0)
    for path in NETCDF3:
        with read(path) as parsed:
            description: Any = parsed.description
        dims, variables = description["dimensions"], description["variables"]
        # netCDF-C refuses a name that is not UTF-8, and cannot read a streamed record count, as
        # formats/netcdf3/tests/test_netcdf3.py says
        try:
            ds = None if description["numrecs"] is None else netCDF4.Dataset(path)
        except UnicodeDecodeError:
            ds = None
        if ds is not None:
            with ds:
                seen["netcdf4"] += 1
                assert description["version"] == NC_VERSIONS[ds.data_model], path.name
                assert [(d["name"], d["length"] == 0) for d in dims] == [
                    (d.name, d.isunlimited()) for d in ds.dimensions.values()], path.name
                for d in dims:
                    if d["length"]:
                        assert d["length"] == len(ds.dimensions[d["name"]]), path.name
                    else:
                        assert description["records"] == len(ds.dimensions[d["name"]]), path.name
                        seen["records"] += description["records"] > 0
                assert [v["name"] for v in variables] == list(ds.variables), path.name
                assert [(a["name"], as_netcdf4(a["value"])) for a in description["attributes"]] == [
                    (k, netcdf4_value(ds.getncattr(k))) for k in ds.ncattrs()], path.name
                for v, theirs in zip(variables, ds.variables.values(), strict=True):
                    at = f"{path.name}: {theirs.name}"
                    assert [dims[d]["name"] for d in v["dimensions"]] == list(theirs.dimensions), at
                    assert v["type"] == NC_DTYPES[str(theirs.dtype)], at
                    assert v["shape"] == list(theirs.shape), at
                    unlimited = bool(theirs.dimensions) and ds.dimensions[theirs.dimensions[0]].isunlimited()
                    assert v["record"] == unlimited, at
                    assert [(a["name"], as_netcdf4(a["value"])) for a in v["attributes"]] == [
                        (k, netcdf4_value(theirs.getncattr(k))) for k in theirs.ncattrs()], at
                    for a in v["attributes"]:
                        value = theirs.getncattr(a["name"])
                        text = isinstance(value, str)
                        assert a["type"] == ("NC_CHAR" if text else NC_DTYPES[str(np.asarray(value).dtype)]), at
                        assert a["count"] == (len(value.encode()) if text else np.asarray(value).size), at
                        seen["attributes"] += 1
        try:
            f = HeaderOrder(path, "r", mmap=False)
        except ValueError:  # CDF-5, or a streamed record count
            continue
        with f:
            seen["scipy"] += 1
            assert description["version"] == f.version_byte, path.name
            assert description["numrecs"] == description["records"] == cast("Any", f)._recs, path.name
            theirs = [(name, NC_TYPECODES[t], vsize, begin) for name, t, vsize, begin in getattr(f, "in_order", [])]
            assert [(latin1(v["name"]), v["type"], v["vsize"], v["begin"]) for v in variables] == theirs, path.name
    assert seen["netcdf4"] >= 6, seen
    assert seen["scipy"] >= 6, seen
    assert seen["records"], seen
    assert seen["attributes"], seen


def test_a_parsed_netcdf3_file_describes_every_variable_and_no_decision():
    """`Parsed.description` of a netCDF3 file holds every variable and attribute, those the
    hierarchy does not present among them, and none of the hierarchy's decisions: no node name, no
    Zarr data type, fill value, codec or chunk."""
    with read(paths.of("netcdf3").fixtures / "netcdf3_unpresented.nc") as parsed:
        description: Any = parsed.description
        assert set(description) == {"version", "numrecs", "records", "recsize", "header", "dimensions", "attributes",
                                    "variables", "elements"}
        names = [v["name"] for v in description["variables"]]
        assert {"latin1": "bad\xff"} in names
        assert {"__hidden", "refkv_source", "a/b", "zarr.json"} <= {n for n in names if isinstance(n, str)}
        assert names.count("v") == 2
        assert [a["name"] for a in description["attributes"]] == ["zarr_conventions", "ok", "ok"]
        decisions = {"path", "data_type", "fill_value", "codecs", "chunk_shape"}
        assert not any(decisions & set(v) for v in description["variables"])
        assert parsed.ir.path(description["elements"]["header"]) == "header"


ZARR = sorted(p for d in ("zarr2", "zarr3") for p in paths.of(d).fixtures.iterdir() if "reject" not in p.name)


def zarr_node(path: Path, array: StoredArray) -> str:
    """The node a Zarr store's stored array is keyed by: its document's directory, by the path of
    the document's object, or, in the zip form, of the document's entry, by the entry's name."""
    key = cast("str", array.path)
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as z:
            key = z.infolist()[int(key.removeprefix("entries/"))].filename
    return key.rpartition("/")[0]


def grid_units(a: StoredArray) -> int:
    """The units of a description's grid: along an `Each` axis as many as cover it, along a listed
    axis as many as it lists."""
    grid, shape = cast("Any", a.grid), cast("tuple[int, ...]", a.shape)
    return math.prod(-(-n // axis.length) if isinstance(axis, Each)
                     else sum(r[1] if isinstance(r, tuple) else 1 for r in axis.runs)
                     for axis, n in zip(grid.axes, shape, strict=True))


def has_empty_object(path: Path, node: str) -> bool:
    """Whether a store, listed or zipped, has an object of no bytes below the node."""
    prefix = f"{node}/" if node else ""
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as z:
            return any(i.filename.startswith(prefix) and i.file_size == 0 and not i.is_dir() for i in z.infolist())
    return any(f.is_file() and f.stat().st_size == 0 for f in (path / node).rglob("*"))


def numpy_type(t: Any) -> Any:
    """A Zarr v2 `dtype` as NumPy takes it: a type string, or a structure's fields, each a list."""
    return t if isinstance(t, str) else [(f[0], numpy_type(f[1]), *f[2:]) for f in t]


def stored_type(document: dict[str, Any]) -> np.dtype | None:
    """The NumPy type of an array's elements as the store holds them, of its document: a Zarr v2
    `dtype`; a Zarr v3 core data type in the byte order of its `bytes` codec. None for a type
    of no fixed size."""
    if "dtype" in document:
        return None if document["dtype"] == "|O" else np.dtype(numpy_type(document["dtype"]))
    if not isinstance(document["data_type"], str) or document["data_type"] == "string":
        return None
    serializer = next(c for c in document["codecs"] if c["name"] != "transpose")
    if serializer["name"] == "sharding_indexed":
        serializer = next(c for c in serializer["configuration"]["codecs"] if c["name"] != "transpose")
    endian = serializer.get("configuration", {}).get("endian")
    return np.dtype(document["data_type"]).newbyteorder(">" if endian == "big" else "<" if endian == "little" else "=")


def test_zarr_stores_read_from_their_stored_arrays_as_zarr_python_reads_them(monkeypatch):
    """Every accepted Zarr v2 and v3 fixture, listed and zipped: each stored array of an element
    of whole bytes whose codecs Zarr can follow with `bytes`, written with `stored_array` as raw
    bytes of the element's size (the description names no data type) and with the description's
    fill value, reads back, byte for byte, what zarr-python reads of the store's own array in the
    type the store holds, chunks it leaves out included. The description's fill value is the bytes
    of zarr-python's, and its stored type is that type, byte order included. refkv's own output is never made."""
    async def no_output(_self):
        raise AssertionError("refkv's own output was built")

    monkeypatch.setattr(Parsed, "_output_async", no_output)
    seen = dict.fromkeys(("zarr2", "zarr3", "zip", "compressed", "fortran", "transposed", "missing", "fill",
                          "not followed", "sharded", "no item_bits", "no grid", "zarr-python refuses",
                          "empty chunk"), 0)
    for path in ZARR:
        fmt = 2 if paths.fixture_key(path).startswith("zarr2/") else 3
        with read(path) as parsed:
            stored = parsed.ir.stored_arrays()
            built: dict[str, tuple[Array, bytes | None, StoredType | None]] = {}
            for k, a in enumerate(stored.arrays):
                chain = stored.chains[a.chains[0]] if a.chains else ()
                seen["no grid"] += a.grid is None
                seen["no item_bits"] += a.grid is not None and a.item_bits is None
                if a.grid is None or a.item_bits is None:
                    continue
                try:
                    zarr_codecs(chain)
                except ValueError:  # a filter or a serializer: Zarr does not follow `bytes` with it
                    seen["not followed"] += 1
                    continue
                fill = a.grid.sparse.fill if a.grid.sparse else None
                given = base64.b64decode(cast("Any", fill).param.value) if fill is not None else None
                n = a.item_bits // 8
                raw = {"name": "raw_bytes", "configuration": {"length_bytes": n}}
                array = stored_array(parsed, k, raw, fill_value=base64.b64encode(given or bytes(n)).decode())
                built[zarr_node(path, a)] = (array, given, a.stored_type)
                seen["missing"] += len(parsed.ir.units(k)) < grid_units(a)
                seen["compressed"] += bool(chain)
                seen["fortran" if fmt == 2 else "transposed"] += a.axes is not None
            # each chunk's row of the manifest carries its array's stored type, as the description gives it
            types = [a["stored_type"] for a in json.loads(parsed.ir.stored_arrays_json())["arrays"]]
            by_path = {a.path: k for k, a in enumerate(stored.arrays)}  # Zarr: one array to a document
            for row in pa.table(parsed.manifest()).select(["path", "stored_type"]).to_pylist():
                row_type = None if row["stored_type"] is None else json.loads(row["stored_type"])
                assert row_type == types[by_path[row["path"]]], f"{path.name}: {row['path']}"
            out = Written({"zarr.json": dump({"zarr_format": 3, "node_type": "group", "attributes": {}})})
            for node, (array, _, _) in built.items():
                out |= array.entries(to=node)
            ours = refkv.zarr.store(seal(out, [parsed]))
        theirs: Any = (zarr.storage.ZipStore(path, mode="r") if path.suffix == ".zip"
                       else zarr.storage.LocalStore(path, read_only=True))
        for node, (_, given, typed) in built.items():
            at = f"{path.name}: /{node}"
            if has_empty_object(path, node):
                # which zarr-python decodes as a chunk of no bytes, and the description holds no
                # unit of
                seen["empty chunk"] += 1
                continue
            try:
                original = zarr.open_array(theirs, path=node, mode="r", zarr_format=fmt)
            except (KeyError, TypeError, ValueError):
                # a document zarr-python does not read: a codec's member numcodecs does not take
                # (lz4's `writer`), a data type it has not (a nested structure), no fill value
                seen["zarr-python refuses"] += 1
                continue
            values = np.asarray(original[...])
            held = stored_type(original.metadata.to_dict())
            assert held is not None, at
            assert typed is not None, at
            assert numpy_dtype(typed) == held, at  # a structure's members too, not only its size
            got = zarr.open_array(ours, path=node, mode="r", zarr_format=3)
            assert got.shape == original.shape, at
            want = np.ascontiguousarray(values.astype(held)).tobytes()
            assert np.ascontiguousarray(got[...]).tobytes() == want, at
            # a sharded array, its units its inner chunks
            codecs: Any = original.metadata.to_dict().get("codecs", ())
            seen["sharded"] += any(c["name"] == "sharding_indexed" for c in codecs)
            if given is not None:
                assert np.asarray(original.metadata.fill_value).astype(held).tobytes() == given, at
            seen["fill"] += given is not None
            seen["zip"] += path.suffix == ".zip"
            seen[f"zarr{fmt}"] += 1
    assert all(seen.values()), seen


def documents_of(description: dict[str, Any]) -> list[tuple[str, dict[str, Any]]]:
    """Each document a Zarr store's description gives, by key: a Zarr v2 node's documents, or a
    Zarr v3 candidate's `zarr.json`."""
    if "nodes" in description:
        return [(d["key"], d) for n in description["nodes"] for d in (n.get("document"), n.get("attributes")) if d]
    return [(f"{c['path']}/zarr.json" if c["path"] else "zarr.json", c) for c in description["candidates"]]


def test_a_parsed_zarr_stores_description_is_its_documents_as_json_reads_them():
    """Every accepted Zarr v2, OME-Zarr and Zarr v3 fixture, listed and zipped: each document the
    description gives as parsed is what Python's `json` reads of the store's object; one it gives
    as not parsed or not read, Python's `json` does not read either. The description holds none of
    the hierarchy's decisions (no `zarr.json` written, no source metadata, no chunk grid), and an
    array the profile leaves out is described as any other."""
    seen = dict.fromkeys(("json", "error", "unread", "zip", "ome-zarr", "zarr2 left out", "zarr3 left out"), 0)
    for path in [*ZARR, *sorted(p for p in paths.of("ome-zarr").fixtures.iterdir() if "reject" not in p.name)]:
        with read(path) as parsed:
            description: Any = parsed.description
            assert description is not None, path.name
            assert description["profile"] == parsed.profile, path.name
            nodes = description.get("nodes", description.get("candidates"))
            assert not any({"zarr", "s", "grid", "doc", "sep"} & set(n) for n in nodes), path.name
        with zipfile.ZipFile(path) if path.suffix == ".zip" else contextlib.nullcontext() as z:
            for key, d in documents_of(description):
                raw = cast("Any", z).read(key) if z is not None else (path / key).read_bytes()
                if "json" in d:
                    assert json.loads(d["json"]) == json.loads(raw), f"{path.name}: {key}"
                    seen["json"] += 1
                    continue
                if "error" in d:
                    with pytest.raises(json.JSONDecodeError):
                        json.loads(raw)
                seen["error" if "error" in d else "unread"] += 1
        seen["zip"] += path.suffix == ".zip"
        seen["ome-zarr"] += parsed.profile == "ome-zarr"
        if path.name == "zarr2_left_out":  # every array is described, the ones left out among them
            arrays = {n["path"] for n in description["nodes"] if n["kind"] == "array"}
            assert arrays == {z.parent.relative_to(path).as_posix() for z in path.rglob(".zarray")}, path.name
            seen["zarr2 left out"] += 1
        if path.name == "zarr3_left_out":  # every candidate is described, those left out and below them
            candidates = {c["path"] for c in description["candidates"]}
            found = {"" if z.parent == path else z.parent.relative_to(path).as_posix() for z in path.rglob("zarr.json")}
            assert candidates == found, path.name
            seen["zarr3 left out"] += 1
    assert all(seen.values()), seen
