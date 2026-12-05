"""The goal of the stored type for every format at once (spec/stored-array.md §2.6
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#26-the-stored-type>): every
accepted input of the corpus, of every format, against one rule and its format's independent
reader.

The rule, the spec's: an array has a stored type where its elements have a size (`item_bits`) and no
codec of any of its chains makes elements of a type the IR does not know, unless its reader says
the elements are of no type the IR models (objects, or a long double, whose layout is the
machine's); whether it has a grid does not matter. The codecs of an unknown type are `lerc`,
whose blob holds its own type, and `source`, the source's own codec, but of a profile whose file
says what its encodings decode to (`SOURCES_DECLARE`). The type is the reader's dtype of the
elements, integers of other than 8, 16, 32 or 64 bits compared as the reader unpacks them. Where
the reader reads a type and no such codec is in the way, the IR gives the elements a size. Of an
array its reader has no view of, the rule's exception, what the reader says, cannot be read: such
an array whose source leaves its elements' type in doubt is listed in `DOUBTED`, with why.

The arrays of the formats already typed that break the rule are listed in `KNOWN`, by array, each
with what is to settle; only whether such an array has a type is excused, the way its reason says,
and its type, where it has one, is still the reader's.

Every array the rule types has its reader's view, or is listed in `LEFT_OUT` with why its reader
has none. Every profile of the registry is in one of three lists: `READERS`, whose arrays are
checked so; `NO_READER`, which have no reader here yet, so that only a type the rule does not
allow is found (a reader is what tells an array of objects from one whose type is lost), xfails,
those of no stored arrays failing once they have some; and `UNTYPED`, whose arrays have no stored
type yet, a failure where an input has a type the rule does not allow, else an xfail where it
lacks one the rule wants, and a failure where it keeps the rule with types, as a strict xfail
is (with no reader, an array of objects counts as one the rule wants typed). An excused array, an array left out or
an input of a format no longer pending fails until its entry is removed, so this test is the list
of what is left."""

import json
import re
import urllib.parse
import zipfile
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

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
from refkv.ir.stored import Codec, IntType, StoredType, Value
from refkv.profiles import REGISTRY

# the profiles whose `source` codec decodes to the elements their source declares (rust/refkv-core's
# `array::SOURCES_DECLARE`, which each one's formats/<profile>/stored-arrays.md states)
SOURCES_DECLARE = {"hdf5", "zarr2", "zarr3"}


def unknown_output(c: Codec) -> bool:
    """Whether decoding `c` leaves elements of a type the IR does not know: `lerc`'s, or `source`'s
    but of a profile of `SOURCES_DECLARE`."""
    match c.name:
        case "lerc":
            return True
        case "source":
            f = c.parameters.get("format")
            return not (isinstance(f, Value) and f.value in SOURCES_DECLARE)
        case _:
            return False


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
    """The dtype a reader gives elements of the stored type `t`: an integer of other than 8, 16, 32
    or 64 bits (`item_bits` 1, 4, 12 or 24, say) as the smallest of NumPy's integers that holds
    it, which readers unpack it to; any other, [`numpy_dtype`]'s (an odd width inside another
    type is not met yet, and fails there)."""
    if isinstance(t, IntType) and t.bits not in (8, 16, 32, 64):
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
    `astropy_dtype`); a heap, which astropy gives no dtype of, as the standard's bytes."""
    stored = parsed.ir.stored_arrays()
    out: Expected = {}
    unscaled = {"do_not_scale_image_data": True}
    with fits.open(path, disable_image_compression=True, **unscaled) as tables, fits.open(path, **unscaled) as images:
        units: Any = tables  # an HDUList's item is an HDU, which its stubs do not say
        for i, a in enumerate(stored.arrays):
            key = parsed.ir.path(a.element) or ""
            hdu = int(key.removeprefix("stream/").split("/")[1])
            tiled = hdu < len(tables) and units[hdu].header.get("ZIMAGE", False) is True
            if a.index == (2 if tiled else 1):
                out[i] = np.dtype("V1")
                continue
            want = astropy_dtype(images if tiled and a.index == 0 else tables, tables, hdu)
            table = (
                want is not None
                and a.index == (1 if tiled else 0)
                and isinstance(units[hdu], (fits.BinTableHDU, fits.TableHDU))
            )
            row = units[hdu].header.get("NAXIS1") if table else None
            if want is None:
                out[i] = LeftOut("astropy reads no data of it")
            elif row is not None and want.itemsize != row:
                # fields that do not fill NAXIS1: readers do not agree where a row is
                out[i] = LeftOut("astropy's rows are its fields' bytes, not NAXIS1")
            else:
                out[i] = want
    return out


def dicom(path: Path, parsed: Parsed) -> Expected:
    """pydicom's dtype of the Pixel Data's samples (`pixel_dtype`), and of a lookup table's
    entries as `apply_color_lut` sizes them."""
    arrays = parsed.ir.stored_arrays().arrays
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
    """The byte order a Zarr v3 array's elements are laid out in, from the codecs as its `zarr.json`
    lists them: the `endian` of the first codec after the leading transposes where it is `bytes`,
    or a sharded array's inner one's; none where another codec comes first, an array-to-array
    one that gives the elements its own order, or where an entry is not a codec's, as refkv gives
    elements of more than a byte no type there."""
    if not isinstance(codecs, list):
        return None
    named = []
    for c in codecs:
        if isinstance(c, str):
            named.append((c, {}))
        elif isinstance(c, dict) and isinstance(c.get("name"), str):
            config = c.get("configuration", {})
            if not isinstance(config, dict):
                return None
            named.append((c["name"], config))
        else:
            return None
    rest = [c for k, c in enumerate(named) if any(n != "transpose" for n, _ in named[: k + 1])]
    match rest[:1]:
        case [("sharding_indexed", config)]:
            return endian(config.get("codecs", []))
        case [("bytes", config)]:
            return config.get("endian")
        case _:
            return None


def v3_order(want: np.dtype, codecs: list) -> np.dtype | None:
    """A Zarr v3 array's dtype `want` in its `bytes` codec's order; none for elements of more than a
    byte, but bytes, whose order the codec does not say (zarr-python assumes little-endian, or, for
    a struct of single bytes, needs none; no fixture holds either)."""
    if want.itemsize == 1 or (want.kind in "SV" and want.names is None and want.subdtype is None):
        return want
    order = endian(codecs)
    return None if order is None else want.newbyteorder("<" if order == "little" else ">")


def source_key(path: Path, ir_path: str) -> str:
    """The key of the document the IR path `ir_path` of a Zarr store's array is of: in the zip
    form, the name of the entry `entries/<i>`; listed, the path with each name the IR escapes
    (percent-encoded, then `~` and an index; design/IR.md, Names) given back."""
    if ir_path.startswith("entries/"):
        with zipfile.ZipFile(path) as z:
            return z.infolist()[int(ir_path.split("/")[1])].filename
    escaped = re.compile(r"(.*)~\d+")
    return "/".join(urllib.parse.unquote(m[1]) if (m := escaped.fullmatch(s)) else s for s in ir_path.split("/"))


def document(path: Path, key: str) -> dict:
    """The JSON document of the Zarr store at `path` under `key`."""
    if path.is_file():
        with zipfile.ZipFile(path) as z:
            return json.loads(z.read(key))
    return json.loads((path / key).read_text())


def v2_fields(d: str | list) -> Any:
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
        out[i] = None if want is None else v3_order(want, doc.get("codecs", []))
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

# the formats whose arrays have no stored type yet, each with what is missing (the work is
# d-v-b/refkv#459's, the element type for every format)
NONE_YET = "its arrays have no stored type yet"
UNTYPED = {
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
        NONE_YET,
    ),
    "safetensors": f"{NONE_YET}, and bfloat16 and the float8, float6 and float4 formats are not in the model",
    "h5j": "its MP4 tracks have no stored type yet",
}
# the formats whose types no reader here compares yet
NO_ARRAYS = "no stored arrays yet"
NO_READER = {
    # typed by the HDF5 code, but nothing names an IMS array's dataset for h5py: the arrays table
    # (d-v-b/refkv#561) gives an HDF5 object header, and the description's `data` numbers objects
    # otherwise than the IR's `objects/<n>`
    "ims": "nothing names an IMS array's dataset yet",
    **dict.fromkeys(("mp3", "n5", "precomputed", "mrc-dataset"), NO_ARRAYS),
}
# the arrays of a format of `READERS` whose having a type differs from the rule, by input and
# array, with what is to settle (none does); and the way each reason's arrays break the rule: a
# type the rule does not allow ("forbidden"), or none where it wants one ("missing")
WAY: dict[str, str] = {}
KNOWN: dict[str, dict[str, str]] = {}
# the arrays a reader has no view of, by input
LEFT_OUT: dict[str, set[str]] = {
    "dicom/dicom_reconstruction.dcm": {"dataset/00880200[0]", "dataset/00880200[1]"},
    "fits/fits_bintable_same_name.fits": {"hdus/1/header[0]"},
    "fits/fits_bintable_short_form.fits": {"hdus/1/header[0]"},
    "fits/fits_bintable_unnamed.fits": {"hdus/1/header[0]"},
    "fits/fits_comp_hand_absent_tile.fits": {"hdus/1/header[0]"},
    "fits/fits_comp_hand_no_ztile.fits": {"hdus/1/header[0]"},
}
# the arrays whose source leaves their elements' type in doubt, the rule's exception that their
# reader would tell or has no view of, by input and array, with why: they have none
DOUBTED: dict[str, dict[str, str]] = {
    "dicom/dicom_reconstruction.dcm": {"dataset/00880200[0]": "no Pixel Representation gives the samples' sign"},
}


def refused() -> dict[str, str]:
    """The inputs a conformance manifest records refkv as refusing (`plain.error` "Rejected"), with
    the message: a file that is a part of another, which refkv reads from that one, a broken file
    of a DICOM series, or one of what the profile does not read. The test skips such an input only
    where `read` refuses it so."""
    out = {}
    for manifest in paths.ROOT.glob("formats/*/conformance/*.jsonl"):
        for line in manifest.read_text().splitlines():
            entry = json.loads(line)
            if entry.get("plain", {}).get("error") == "Rejected":
                out[entry["input"]] = entry["plain"]["message"]
    return out


REFUSED = refused()
INPUTS = [k for k in inputs() if not rejected(k)]


def test_the_lists_name_inputs_and_profiles():
    """Every profile of the registry is in one of `READERS`, `NO_READER` and `UNTYPED`, and
    `KNOWN`, `LEFT_OUT` and `DOUBTED` name inputs of the corpus, so that a profile added, or an
    input or profile renamed, leaves no entry behind."""
    lists = [set(READERS), set(NO_READER), set(UNTYPED)]
    assert sorted(p for names in lists for p in names) == sorted(str(e["name"]) for e in REGISTRY)
    assert set(KNOWN) | set(LEFT_OUT) <= set(INPUTS)
    assert set(DOUBTED) <= set(INPUTS)


@pytest.mark.filterwarnings(PYTHON2)
@pytest.mark.filterwarnings("ignore::astropy.utils.exceptions.AstropyUserWarning")
@pytest.mark.parametrize("key", INPUTS)
def test_stored_types_are_the_readers(key):
    """Every array of the input `key` against the rule and its format's reader (the module says
    how)."""
    path = paths.fixture(key.removesuffix("/"))
    try:
        parsed = read(str(path))
    except Rejected as e:
        if REFUSED.get(key) == str(e):
            pytest.skip("refkv refuses it, as its conformance manifest records")
        raise
    with parsed:
        said, left_out = check(path, parsed)
        profile = parsed.profile
        stored_arrays = parsed.ir.stored_arrays().arrays
        typed_arrays = any(a.stored_type is not None for a in stored_arrays)
    if profile in UNTYPED:
        assert key not in KNOWN, f"{profile} has no reader: remove {key} from KNOWN"
        assert key not in LEFT_OUT, f"{profile} has no reader: remove {key} from LEFT_OUT"
        assert key not in DOUBTED, f"{profile} has no reader: remove {key} from DOUBTED"
        assert not [m for _, kind, m in said if kind == "forbidden"], "\n".join(m for *_, m in said)
        if said:
            pytest.xfail(f"{profile}: {UNTYPED[profile]}")
        if typed_arrays:
            pytest.fail(f"{profile}: {key} keeps the rule with types; move the format to READERS or NO_READER")
        return  # nothing in it to type
    known = KNOWN.get(key, {})
    assert not known or profile in READERS, f"{profile} has no reader, and KNOWN excuses arrays of {key}"
    excused = {(at, WAY[reason]) for at, reason in known.items()} | {(at, "missing") for at in DOUBTED.get(key, {})}
    assert not [m for at, kind, m in said if (at, kind) not in excused], "\n".join(m for *_, m in said)
    assert not excused - {(at, kind) for at, kind, _ in said}, "an excuse of an array that keeps the rule"
    assert set(left_out) == LEFT_OUT.get(key, set()), f"left out: {left_out}"
    if profile in NO_READER:
        assert not (NO_READER[profile] == NO_ARRAYS and stored_arrays), f"{profile} has stored arrays now"
        pytest.xfail(f"{profile}: {NO_READER[profile]}")
    if known:
        pytest.xfail("; ".join(sorted(set(known.values()))))


def check(path: Path, parsed: Parsed) -> tuple[list[tuple[str, str, str]], dict[str, str]]:
    """What disagrees with the rule or the reader among the input's arrays, each the array, the
    kind of disagreement and what it is; and the arrays its reader has no view of, with why.
    Of a format of `NO_READER`, only that no array has a type the rule does not allow."""
    reader = READERS.get(parsed.profile)
    expected = reader(path, parsed) if reader is not None else {}
    said, left_out = [], {}
    stored = parsed.ir.stored_arrays()
    for i, a in enumerate(stored.arrays):
        at = f"{parsed.ir.path(a.element)}[{a.index}]"
        unknown = {c.name for chain in a.chains for c in stored.chains[chain] if unknown_output(c)}
        view = expected.get(i, LeftOut("the reader has no view of it, and says not why")) if reader else None
        if isinstance(view, LeftOut):
            left_out[at] = view.why
            view = None
        elif reader is not None and view is None:
            unknown.add("the reader's")
        if view is not None and not unknown and a.item_bits is None:
            said.append((at, "size", f"{at}: the reader reads {view}, and the IR gives its elements no size"))
        has_type = a.item_bits is not None and not unknown
        if has_type != (a.stored_type is not None) and (parsed.profile not in NO_READER or not has_type):
            rule = f"{'one' if has_type else 'none'}"
            rule = f"{'no' if has_type else 'a'} stored type ({a.stored_type}), the rule says {rule}"
            said.append((at, "missing" if has_type else "forbidden", f"{at}: {rule}"))
        if a.stored_type is not None and view is not None and element_dtype(a.stored_type) != view:
            said.append((at, "dtype", f"{at}: {element_dtype(a.stored_type)}, the reader's {view}"))
    return said, left_out
