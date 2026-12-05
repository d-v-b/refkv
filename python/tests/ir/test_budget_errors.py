"""A limit of refkv's budget that a source passes is an error naming the limit, `BudgetExceeded`,
which the caller handles by raising that limit (`read(..., limits={name: value})`): no limit changes
what refkv reads of a source, so a source read with its limits raised is described as one read with
no limit in the way. The stored arrays' JSON form has no mark of a source left undescribed."""

import json

import paths
import pytest

from refkv.build import read
from refkv.errors import BudgetExceeded, Rejected

# an input of each shape of describing: a file, a store whose files are grafted, a file whose parser
# fits its arrays to the chunk map itself (DICOM, ND2), and one of several arrays and chains (HDF5)
INPUTS = [
    "npy/npy_c_float64.npy",
    "zarr3/zarr3_hierarchy",
    "hdf5/hdf5_compounds.h5",
    "dicom/dicom_bigendian_mono16.dcm",
    "nd2/nd2_compressed_positions.nd2",
]
# the IR's limits (spec/zarrify.md, the budget): its records, its elements with every run expanded,
# the stored arrays' descriptions and their chunk map's entries
LIMITS = ["records", "elements", "descriptions", "rows"]


def stored(key: str, **opts) -> str:
    return read(str(paths.fixture(key)), **opts).ir.stored_arrays_json()


@pytest.mark.parametrize("key", INPUTS)
@pytest.mark.parametrize("limit", LIMITS)
def test_a_limit_passed_is_an_error_and_raised_reads_the_source_in_full(key, limit):
    """At a limit of 1 the input passes it, which is `BudgetExceeded` naming it (a rejection), and
    with it raised the input's stored arrays are those of a read at the default limits."""
    full = stored(key)
    with pytest.raises(BudgetExceeded) as e:
        stored(key, limits={limit: 1})
    assert isinstance(e.value, Rejected)
    assert e.value.limit == limit
    assert f'limit "{limit}"' in str(e.value)
    assert stored(key, limits={limit: 2**62}) == full


@pytest.mark.parametrize("key", INPUTS)
def test_the_stored_arrays_have_no_undescribed_mark(key):
    """A source is described in full or refused, so the JSON form names no source left undescribed."""
    assert "undescribed" not in json.loads(stored(key))


def test_a_limit_of_no_name_refkv_has_is_refused():
    with pytest.raises(ValueError, match="no limit"):
        stored(INPUTS[0], limits={"chunk_map": 10})


def test_a_negative_limit_is_refused():
    with pytest.raises(ValueError, match="rows"):
        stored(INPUTS[0], limits={"rows": -1})
