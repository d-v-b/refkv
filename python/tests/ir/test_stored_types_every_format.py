"""The goal of the stored type for every format at once (spec/stored-array.md §2.6
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): every
accepted input of the corpus, of every format, against one rule and its format's independent
reader.

The rule: an array has a stored type where its elements have a size (`item_bits`) and no codec
of any of its chains makes elements of a type the IR does not know, unless its reader says the
elements are of no type the IR models (objects, or a long double, whose layout is the
machine's). The codecs of an unknown type are `source`, the source's own codec, and `lerc`,
whose blob holds its own type, which no parser reads. The type is the reader's dtype of the
elements, integers of fewer bits than their bytes compared as the reader unpacks them. Where
the reader reads a type and no such codec is in the way, the IR gives the elements a size.

The rule is the one d-v-b/refkv#459 settles for every format, and differs from the spec as it
stands: the spec gives no type to a description with no grid ([§6](
https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#6-in-the-ir)) and lets a chain
that begins with `source` have one, and `lerc`'s entry gives its own. The inputs of the formats
already typed that differ are listed in `KNOWN`, each with what is to settle.

Every array the rule types has its reader's view, or its reader says why it has none. A format
whose arrays have no type, or whose reader is not yet registered here, is listed in `NOT_YET`:
it is an xfail where it fails, and fails where it passes, as a strict xfail would, so this test
is the list of what is left."""

import json
import re
import urllib.parse
import zipfile
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

import numpy as np
import paths
import pydicom
import pytest
from astropy.io import fits
from corpus import inputs, rejected
from pydicom.pixels.utils import pixel_dtype
from pydicom.uid import ExplicitVRBigEndian
from test_stored_arrays import PYTHON2, against_numpy, astropy_dtype, described, h5py_datasets, numpy_dtype
from zarr.core.dtype import get_data_type_from_json

from refkv.build import Parsed, read
from refkv.errors import Rejected
from refkv.ir.stored import IntType, StoredType
from refkv.profiles import REGISTRY

# the codecs whose elements are of a type the IR does not know
UNKNOWN_OUTPUT = {"source", "lerc"}


@dataclass(frozen=True)
class LeftOut:
    """An array a reader has no view of, and why."""

    why: str


# what a reader says of each stored array, by its position: the dtype it reads the elements as;
# None where they are of no type the IR models; or why it has no view of them
type Expected = dict[int, np.dtype | LeftOut | None]


def machine_dependent(dtype: np.dtype) -> bool:
    """Whether `dtype` is a long double or its complex number, whose layout is the machine's."""
    return (dtype.kind, dtype.itemsize) in {("f", 12), ("f", 16), ("c", 24), ("c", 32)}


def typed(dtype: np.dtype | None) -> np.dtype | None:
    """A reader's dtype as the rule takes it: none for objects, variable-length strings and long
    doubles."""
    return None if dtype is None or dtype.hasobject or dtype.kind == "T" or machine_dependent(dtype) else dtype


def element_dtype(t: StoredType) -> np.dtype:
    """The dtype a reader gives elements of the stored type `t`: an integer of fewer bits than
    whole bytes (`item_bits` 1, 4 or 12, say) as the integer of the fewest whole bytes that holds
    it, which readers unpack it to; any other, [`numpy_dtype`]'s."""
    if isinstance(t, IntType) and (t.bits < 8 or t.bits % 8):
        size = max(1, (t.bits + 7) // 8)
        size = 1 << (size - 1).bit_length()
        order = {"little": "<", "big": ">", None: "|"}[t.order] if size > 1 else "|"
        return np.dtype(f"{order}{'i' if t.signed else 'u'}{size}")
    return numpy_dtype(t)


def npy(path: Path, _parsed: Parsed) -> Expected:
    """NumPy's reading of each header (test_stored_arrays.py's `against_numpy`): none for an
    object array or a type of no bytes."""
    _, stored, facts = described(path)
    position = {a.path: i for i, a in enumerate(stored.arrays)}
    return {
        position[d.path]: None if bits is None else typed(dtype)
        for d, (_, _, bits, _, dtype) in against_numpy(path, stored, facts)
    }


def hdf5(path: Path, _parsed: Parsed) -> Expected:
    """h5py's dtype of each dataset (test_stored_arrays.py's `h5py_datasets`)."""
    with h5py_datasets(path) as datasets:
        return {i: typed(ds.dtype) for i, (_, ds) in enumerate(datasets)}


def fits_(path: Path, parsed: Parsed) -> Expected:
    """astropy's dtype of each array, the values unscaled (test_stored_arrays.py's
    `astropy_dtype`); a heap's, bytes."""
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
            row = tables[hdu].header.get("NAXIS1") if a.index == 0 and not tiled and want is not None else None
            if want is None:
                out[i] = LeftOut("astropy reads no data of it")
            elif want.names is not None and row is not None and want.itemsize != row:
                # fields that do not fill NAXIS1: readers do not agree where a row is
                out[i] = LeftOut("astropy's rows are its fields' bytes, not NAXIS1")
            else:
                out[i] = want
    return out


def dicom(path: Path, parsed: Parsed) -> Expected:
    """pydicom's dtype of the Pixel Data's samples (`pixel_dtype`), and of a lookup table's
    entries as `apply_color_lut` sizes them."""
    arrays = parsed.ir.stored_arrays().arrays
    if path.is_dir():
        return dict.fromkeys(range(len(arrays)), LeftOut("a series: test_dicom_stored.py compares its files"))
    ds = pydicom.dcmread(path)
    order = ">" if ds.file_meta.TransferSyntaxUID == ExplicitVRBigEndian else "<"
    tables = [f"dataset/{0x00281201 + c:08X}" for c in range(3)]
    out: Expected = {}
    for i, a in enumerate(arrays):
        key = parsed.ir.path(a.element) or ""
        if key == "dataset/7FE00010":
            out[i] = pixel_dtype(ds)
        elif key in tables:
            c = tables.index(key)
            entries = int(ds[0x00281101 + c].value[0]) or 65536
            size = len(ds[0x00281201 + c].value) / entries
            out[i] = (
                np.dtype(f"{order if size == 2 else '|'}u{size:.0f}")
                if size in (1, 2)
                else LeftOut("pydicom refuses a table of other than one or two bytes an entry")
            )
        else:
            out[i] = LeftOut("a Pixel Data in an item: test_dicom_stored.py compares it")
    return out


def endian(codecs: list) -> str | None:
    """The byte order a Zarr v3 array's `bytes` codec lays its elements out in, a sharded array's
    inner one's, from the codecs as its `zarr.json` lists them."""
    for c in codecs:
        name, config = (c, {}) if isinstance(c, str) else (c["name"], c.get("configuration") or {})
        if name == "sharding_indexed":
            return endian(config["codecs"])
        if name == "bytes":
            return config.get("endian")
    return None


def source_key(path: Path, ir_path: str) -> str:
    """The key of the document the IR path `ir_path` of a Zarr store's array is of: in the zip
    form, the name of the entry `entries/<i>`; listed, the path with each name the IR escapes
    (percent-encoded, an index after `~`) given back."""
    if ir_path.startswith("entries/"):
        with zipfile.ZipFile(path) as z:
            return z.infolist()[int(ir_path.split("/")[1])].filename
    return "/".join(urllib.parse.unquote(re.sub(r"~\d+$", "", s)) for s in ir_path.split("/"))


def document(path: Path, key: str) -> dict:
    """The JSON document of the Zarr store at `path` under `key`."""
    if path.is_file():
        with zipfile.ZipFile(path) as z:
            return json.loads(z.read(key))
    return json.loads((path / key).read_text())


def v2_fields(d: str | list) -> object:
    """A Zarr v2 `dtype` as NumPy takes it: a structured one's fields as tuples, a field's shape a
    tuple."""
    if isinstance(d, str):
        return d
    return [(f[0], v2_fields(f[1]), *([tuple(f[2])] if len(f) > 2 else [])) for f in d]


def zarr_(path: Path, parsed: Parsed) -> Expected:
    """Each array's dtype, in the byte order the store lays its elements out in: of a Zarr v2
    array, NumPy's reading of its `.zarray`'s `dtype`, which the format takes from NumPy; of a Zarr
    v3 array, zarr-python's reading of its `zarr.json`'s `data_type`, in its `bytes` codec's
    order. The documents alone are read, so a codec zarr-python has no implementation of does not
    stop it."""
    out: Expected = {}
    for i, a in enumerate(parsed.ir.stored_arrays().arrays):
        key = source_key(path, parsed.ir.path(a.element) or "")
        doc = document(path, key)
        if key.rpartition("/")[2] == ".zarray":
            out[i] = typed(np.dtype(v2_fields(doc["dtype"])))
            continue
        want = typed(get_data_type_from_json(doc["data_type"], zarr_format=3).to_native_dtype())
        if want is not None and want.itemsize > 1:
            order = endian(doc["codecs"])
            want = want.newbyteorder("<" if order == "little" else ">") if order else want
        out[i] = want
    return out


READERS: dict[str, Callable[[Path, Parsed], Expected]] = {
    "npy": npy,
    "hdf5": hdf5,
    "fits": fits_,
    "dicom": dicom,
    "zarr2": zarr_,
    "zarr3": zarr_,
    "ome-zarr": zarr_,
}

# the formats whose arrays this test does not yet check, each with what is missing (the work is
# d-v-b/refkv#459's, the element type for every format)
UNTYPED = "its arrays have no stored type yet"
NOT_YET = {
    **dict.fromkeys(
        (
            "tiff",
            "ndpi",
            "qptiff",
            "vsi",
            "safe",
            "envi",
            "nrrd",
            "nifti",
            "netcdf3",
            "mrc",
            "hdf4",
            "czi",
            "lif",
            "nd2",
            "grib",
            "flac",
            "mp4",
        ),
        UNTYPED,
    ),
    "safetensors": f"{UNTYPED}, and bfloat16 and the float8, float6 and float4 formats are not in the model",
    "h5j": "its MP4 tracks have no stored type yet",
    # typed by the HDF5 code, but nothing names an IMS array's dataset for h5py yet: the arrays
    # table (d-v-b/refkv#561) gives each array its name in the source's terms
    "ims": "no reader: nothing names an IMS array's dataset yet",
    **dict.fromkeys(("mp3", "n5", "precomputed", "mrc-dataset"), "no stored arrays yet"),
}
# inputs of a registered format that fail today, by key, with what the rule is to settle
NO_GRID = "an array of elements of a known size has a type, with a grid or without one"
ZARR_SOURCE = (
    "which of Zarr's own codecs, given as `source`, keep the elements' type is to be "
    "stated in spec/stored-array.md section 3.2, and this rule is to follow it"
)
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


def refused() -> set[str]:
    """The inputs a conformance manifest records refkv as refusing (`plain.error`): a file that is a
    part of another, which refkv reads from that one, a broken file of a DICOM series, or one of
    what the profile does not read. The test skips such an input only where `read` refuses it."""
    out = set()
    for manifest in paths.ROOT.glob("formats/*/conformance/*.jsonl"):
        for line in manifest.read_text().splitlines():
            entry = json.loads(line)
            if "error" in entry.get("plain", {}):
                out.add(entry["input"])
    return out


REFUSED = refused()
INPUTS = [k for k in inputs() if not rejected(k)]


def case(key: str) -> object:
    """The input `key`, a strict xfail where `KNOWN` lists it. A format's directory may hold
    another format's inputs (an `.npy` beside GRIB files), so `NOT_YET` is applied by the profile
    `read` decides, in the test."""
    reason = KNOWN.get(key)
    marks = [pytest.mark.xfail(strict=True, reason=reason)] if reason else []
    return pytest.param(key, id=key, marks=marks)


def test_the_lists_name_inputs_and_profiles():
    """`KNOWN` names inputs of the corpus, and `NOT_YET` and `READERS` profiles of the registry, so
    that an input or profile renamed leaves no entry behind."""
    assert set(KNOWN) <= set(INPUTS)
    profiles = {e["name"] for e in REGISTRY}
    assert set(NOT_YET) <= profiles
    assert set(READERS) <= profiles
    assert not set(NOT_YET) & set(READERS)


@pytest.mark.filterwarnings(PYTHON2)
@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
@pytest.mark.parametrize("key", [case(k) for k in INPUTS])
def test_stored_types_are_the_readers(key):
    """Every array of the input `key` against the rule and its format's reader (the module says
    how)."""
    path = paths.fixture(key.removesuffix("/"))
    try:
        parsed = read(str(path))
    except Rejected:
        if key in REFUSED:
            pytest.skip("refkv refuses it, as its conformance manifest records")
        raise
    with parsed:
        said = check(path, parsed)
        pending = NOT_YET.get(parsed.profile)
    if pending is not None:
        if said:
            pytest.xfail(f"{parsed.profile}: {pending}")
        pytest.fail(f"{parsed.profile} passes: remove it from NOT_YET")
    assert not said, "\n".join(said)


def check(path: Path, parsed: Parsed) -> list[str]:
    """What disagrees with the rule or the reader among the input's arrays; with no reader
    registered for its profile, the rule alone, and that."""
    reader = READERS.get(parsed.profile)
    expected = reader(path, parsed) if reader is not None else {}
    said = [] if reader is not None else [f"no reader registered for {parsed.profile}"]
    stored = parsed.ir.stored_arrays()
    for i, a in enumerate(stored.arrays):
        at = f"{parsed.ir.path(a.element)}[{a.index}]"
        unknown = {c.name for chain in a.chains for c in stored.chains[chain]} & UNKNOWN_OUTPUT
        view = expected.get(i, LeftOut("no view")) if reader is not None else None
        want = None if isinstance(view, LeftOut) else view
        if want is not None and not unknown and a.item_bits is None:
            said.append(f"{at}: the reader reads {want}, and the IR gives its elements no size")
        has_type = a.item_bits is not None and not unknown and not (reader is not None and view is None)
        if has_type != (a.stored_type is not None):
            said.append(
                f"{at}: {'no' if has_type else 'a'} stored type ({a.stored_type}), the rule says "
                f"{'one' if has_type else 'none'}"
            )
        elif has_type and reader is not None and i not in expected:
            said.append(f"{at}: the reader has no view of it, and says not why")
        elif has_type and want is not None and element_dtype(a.stored_type) != want:
            said.append(f"{at}: {element_dtype(a.stored_type)}, the reader's {want}")
    return said
