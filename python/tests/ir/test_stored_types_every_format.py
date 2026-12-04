"""The goal of the stored type for every format at once (spec/stored-array.md §2.6
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): every
accepted input of the corpus, of every format, against one rule and its format's independent
reader. An array has a stored type where its elements have a size (`item_bits`) and no codec of
its chains makes elements of a type the IR does not know (`source`, the source's own codec, and
`lerc`, whose blob holds its own type), unless its reader says the elements are of no type the IR
models (an object, say). The type is the reader's dtype of the elements, a reader's unpacking of
fewer than 8 bits aside.

A format whose reader is not yet registered here fails, as one whose arrays have no type does:
both are strict xfails, each with what is missing, so this test is the list of what is left
(d-v-b/refkv#459)."""

import json
from collections.abc import Callable
from pathlib import Path

import numpy as np
import paths
import pydicom
import pytest
import zarr
import zarr.storage
from astropy.io import fits
from corpus import inputs, rejected
from pydicom.pixels.utils import pixel_dtype
from pydicom.uid import ExplicitVRBigEndian
from test_stored_arrays import (
    PYTHON2,
    against_numpy,
    astropy_dtype,
    described,
    h5py_datasets,
    read_dtype,
)
from zarr.codecs import BytesCodec, ShardingCodec

from refkv.build import Parsed, read

# the codecs whose elements are of a type the IR does not know
UNKNOWN_OUTPUT = {"source", "lerc"}

# what a reader says of each stored array, by its position: the dtype it reads the elements as, or
# None where they are of no type the IR models; an array it has no view of is left out
type Expected = dict[int, np.dtype | None]


def refused() -> set[str]:
    """The inputs the conformance manifests record refkv as refusing: a file that is a part of
    another, which refkv reads from that one, or a broken file of a DICOM series."""
    out = set()
    for manifest in paths.ROOT.glob("formats/*/conformance/*.jsonl"):
        for line in manifest.read_text().splitlines():
            entry = json.loads(line)
            if "error" in entry.get("plain", {}):
                out.add(entry["input"])
    return out


def npy(path: Path, _parsed: Parsed) -> Expected:
    """NumPy's reading of each header (test_stored_arrays.py's `against_numpy`): none for an
    object array, a type of no bytes, or a long double, whose layout is the machine's."""
    _, stored, facts = described(path)
    position = {a.path: i for i, a in enumerate(stored.arrays)}
    out: Expected = {}
    for d, (_, _, bits, _, dtype) in against_numpy(path, stored, facts):
        long_double = dtype is not None and (dtype.kind, dtype.itemsize) in {("f", 12), ("f", 16), ("c", 24), ("c", 32)}
        out[position[d.path]] = None if dtype is None or bits is None or long_double else dtype
    return out


def hdf5(path: Path, _parsed: Parsed) -> Expected:
    """h5py's dtype of each dataset (test_stored_arrays.py's `h5py_datasets`)."""
    with h5py_datasets(path) as datasets:
        return {i: None if ds.dtype.hasobject else ds.dtype for i, (_, ds) in enumerate(datasets)}


def fits_(path: Path, parsed: Parsed) -> Expected:
    """astropy's dtype of each array, the values unscaled (test_stored_arrays.py's
    `astropy_dtype`); a heap's, bytes. An array astropy reads no data of is left out."""
    stored = parsed.ir.stored_arrays()
    out: Expected = {}
    unscaled = {"do_not_scale_image_data": True}
    with fits.open(path, disable_image_compression=True, **unscaled) as tables, fits.open(path, **unscaled) as images:
        for i, a in enumerate(stored.arrays):
            key = parsed.ir.path(a.element) or ""
            hdu = int(key.removeprefix("stream/").split("/")[1])
            tiled = hdu < len(tables) and tables[hdu].header.get("ZIMAGE", False) is True
            if a.index == (2 if tiled else 1):
                out[i] = np.dtype("V1")
                continue
            want = astropy_dtype(images if tiled and a.index == 0 else tables, tables, hdu)
            if want is not None:
                out[i] = want
    return out


def dicom(path: Path, parsed: Parsed) -> Expected:
    """pydicom's dtype of the Pixel Data's samples (`pixel_dtype`), and of a lookup table's
    entries as `apply_color_lut` sizes them. A Pixel Data in an item, and a series (a directory),
    are left out: formats/dicom/tests/test_dicom_stored.py compares them."""
    if path.is_dir():
        return {}
    ds = pydicom.dcmread(path)
    order = ">" if ds.file_meta.TransferSyntaxUID == ExplicitVRBigEndian else "<"
    tables = [f"dataset/{0x00281201 + c:08X}" for c in range(3)]
    out: Expected = {}
    for i, a in enumerate(parsed.ir.stored_arrays().arrays):
        key = parsed.ir.path(a.element) or ""
        if key == "dataset/7FE00010":
            out[i] = pixel_dtype(ds)
        elif key in tables:
            c = tables.index(key)
            entries = int(ds[0x00281101 + c].value[0]) or 65536
            size = len(ds[0x00281201 + c].value) / entries
            if size in (1, 2):
                out[i] = np.dtype(f"{order if size == 2 else '|'}u{size:.0f}")
    return out


def endian(codecs: object) -> str | None:
    """The byte order a Zarr v3 array's `bytes` codec lays its elements out in, a sharded array's
    inner one's."""
    for c in codecs:  # type: ignore[attr-defined]
        if isinstance(c, ShardingCodec):
            return endian(c.codecs)
        if isinstance(c, BytesCodec):
            return None if c.endian is None else str(getattr(c.endian, "value", c.endian))
    return None


def zarr_(path: Path, parsed: Parsed) -> Expected:
    """zarr-python's dtype of each array, in the byte order the store lays its elements out in: a
    Zarr v2 array's `dtype`'s, a Zarr v3 array's `bytes` codec's. None for objects and
    variable-length strings; an array zarr-python does not open is left out."""
    store = zarr.storage.ZipStore(path, mode="r") if path.is_file() else zarr.storage.LocalStore(path, read_only=True)
    out: Expected = {}
    for i, a in enumerate(parsed.ir.stored_arrays().arrays):
        node = (parsed.ir.path(a.element) or "").rpartition("/")[0]
        try:
            z = zarr.open_array(store=store, path=node, mode="r")
            want = z.metadata.dtype.to_native_dtype()
        except Exception:  # noqa: BLE001, S112  (whatever zarr-python raises of an array it does not open)
            continue
        if want.kind in "OT":
            out[i] = None
            continue
        if z.metadata.zarr_format == 3 and want.itemsize > 1:
            order = endian(z.metadata.codecs)
            want = want.newbyteorder("<" if order == "little" else ">") if order else want
        out[i] = want
    return out


READERS: dict[str, Callable[[Path, Parsed], Expected]] = {
    "npy": npy, "hdf5": hdf5, "fits": fits_, "dicom": dicom,
    "zarr2": zarr_, "zarr3": zarr_, "ome-zarr": zarr_,
}

# the formats whose arrays this test does not yet check, each with what is missing (the work is
# d-v-b/refkv#459's, the element type for every format)
UNTYPED = "its arrays have no stored type yet"
NOT_YET = {
    **dict.fromkeys(("tiff", "ndpi", "qptiff", "vsi", "safe", "envi", "nrrd", "nifti", "netcdf3", "mrc",
                     "hdf4", "czi", "lif", "nd2", "grib", "flac", "mp4"), UNTYPED),
    "safetensors": f"{UNTYPED}, and bfloat16 and the float8, float6 and float4 formats are not in the model",
    "h5j": "its MP4 tracks have no stored type yet",
    # typed by the HDF5 code, but nothing names an IMS array's dataset for h5py yet: the arrays
    # table (d-v-b/refkv#561) gives each array its name in the source's terms
    "ims": "no reader: nothing names an IMS array's dataset yet",
    **dict.fromkeys(("mp3", "n5", "precomputed", "mrc-dataset"), "no stored arrays yet"),
}
# inputs of a registered format that fail today, by key, with what the rule is to settle
NO_GRID = "an array of elements of a known size has a type, with a grid or without one"
ZARR_SOURCE = ("which of Zarr's own codecs, given as `source`, keep the elements' type is to be "
               "stated in spec/stored-array.md section 3.2, and this rule is to follow it")
KNOWN: dict[str, str] = {
    "dicom/dicom_j2k_ybr_422.dcm": NO_GRID,
    "dicom/dicom_reconstruction.dcm": NO_GRID,
    "zarr3/zarr3_left_out/": NO_GRID,
    "zarr2/zarr2_accepted_compressor_lz4/": ZARR_SOURCE,
    "zarr2/zarr2_codecs/": ZARR_SOURCE,
    "zarr2/zarr2_left_out/": ZARR_SOURCE,
    "zarr3/zarr3_codecs/": ZARR_SOURCE,
    "zarr3/zarr3_hierarchy/": ZARR_SOURCE,
    "zarr3/zarr3_hierarchy.zip": ZARR_SOURCE,
}

REFUSED = refused()
INPUTS = [k for k in inputs() if not rejected(k) and k not in REFUSED]


def case(key: str) -> object:
    """The input `key`, a strict xfail where `KNOWN` lists it. A format's directory may hold
    another format's inputs (an `.npy` beside GRIB files), so `NOT_YET` is applied by the profile
    `read` decides, in the test."""
    reason = KNOWN.get(key)
    marks = [pytest.mark.xfail(strict=True, reason=reason)] if reason else []
    return pytest.param(key, id=key, marks=marks)


@pytest.mark.filterwarnings(PYTHON2)
@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
@pytest.mark.parametrize("key", [case(k) for k in INPUTS])
def test_stored_types_are_the_readers(key):
    """Every array of the input `key` against the rule and its format's reader (the module says
    how). A format of `NOT_YET` is an xfail where it fails, and fails where it passes, as a strict
    xfail would: its entry is then removed."""
    path = paths.fixture(key.removesuffix("/"))
    with read(str(path)) as parsed:
        said = check(path, parsed)
        pending = NOT_YET.get(parsed.profile)
    if pending is not None:
        if said:
            pytest.xfail(f"{parsed.profile}: {pending}")
        pytest.fail(f"{parsed.profile} passes: remove it from NOT_YET")
    assert not said, "\n".join(said)


def check(path: Path, parsed: Parsed) -> list[str]:
    """What disagrees with the rule or the reader among the input's arrays."""
    reader = READERS.get(parsed.profile)
    if reader is None:
        return [f"no reader registered for {parsed.profile}"]
    expected = reader(path, parsed)
    stored = parsed.ir.stored_arrays()
    said = []
    for i, a in enumerate(stored.arrays):
        at = f"{parsed.ir.path(a.element)}[{a.index}]"
        codecs = {c.name for chain in a.chains for c in stored.chains[chain]}
        typed = a.item_bits is not None and not codecs & UNKNOWN_OUTPUT
        if i in expected and expected[i] is None:
            typed = False
        if typed != (a.stored_type is not None):
            said.append(f"{at}: {'no' if typed else 'a'} stored type ({a.stored_type}), the rule says "
                        f"{'one' if typed else 'none'}")
        elif typed and i in expected and read_dtype(a.stored_type) != expected[i]:
            said.append(f"{at}: {read_dtype(a.stored_type)}, the reader's {expected[i]}")
    return said
