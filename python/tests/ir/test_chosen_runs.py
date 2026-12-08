"""A run that takes the chooser that chose its profile (refkv.host.runs `chosen`, `chosen_store`;
spec/zarrify.md §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): the
chooser and the run read within the same limits, as the same profile, so a host that gives a run
another profile's chooser, or a chooser made with other limits, is refused before anything is read;
and a refusal names the profile the store was being read as."""

import json

import paths
import pytest

from refkv import _sync
from refkv.errors import Rejected
from refkv.host import open_store
from refkv.host.planner import new_run, open_transport
from refkv.host.runs import chosen, chosen_store, parse_async, parse_store_async

NPY = str(paths.fixture("npy/npy_c_float64.npy"))
OME = paths.of("ome-zarr").fixtures / "ome_zarr_image_2d"
ZARR2 = paths.fixture("zarr2/zarr2_scalar_root")
URL = "https://data.test/s/"


def store_choice(location, limits=None):
    store = open_store(str(location), URL)
    choice = chosen_store(store, limits)
    assert choice is not None
    return store, choice[1]


def file_choice(transport, limits=None):
    choice = _sync.run(chosen(transport, limits))
    assert choice is not None
    return choice


def run_store(store, fmt="zarr2", **opts):
    try:
        return _sync.run(parse_store_async(store, fmt, **opts))
    finally:
        store.close()


def test_a_run_takes_a_chooser_made_with_its_limits():
    """No limits given is no limits set, whether `None` or `{}`; limits set are the chooser's."""
    for made, given in ((None, None), ({}, None), (None, {}), ({"requests": 2**40}, {"requests": 2**40})):
        store, chooser = store_choice(OME, made)
        assert run_store(store, limits=given, chooser=chooser).profile == "ome-zarr"
        transport = open_transport(NPY, None)
        try:
            fmt, file_chooser = file_choice(transport, made)
            assert new_run(fmt, transport, limits=given, chooser=file_chooser).format == "npy"
        finally:
            transport.close()


def test_a_file_run_given_a_chooser_without_its_profile_is_refused():
    transport = open_transport(NPY, None)
    try:
        _, chooser = file_choice(transport)
        with pytest.raises(ValueError, match="a chooser is given with the profile it chose"):
            _sync.run(parse_async(NPY, transport=transport, chooser=chooser))
    finally:
        transport.close()


def test_a_file_run_given_another_profiles_chooser_is_refused():
    transport = open_transport(NPY, None)
    try:
        _, chooser = file_choice(transport)
        with pytest.raises(ValueError, match="a run of tiff given the chooser of npy"):
            new_run("tiff", transport, chooser=chooser)
    finally:
        transport.close()


def test_a_file_run_given_a_chooser_made_with_other_limits_is_refused():
    transport = open_transport(NPY, None)
    try:
        fmt, chooser = file_choice(transport, {"requests": 2**40})
        with pytest.raises(ValueError, match="a run's limits are its chooser's"):
            new_run(fmt, transport, chooser=chooser)
    finally:
        transport.close()


def test_a_store_run_given_another_formats_chooser_is_refused():
    store, chooser = store_choice(OME)
    with pytest.raises(ValueError, match="a store run of n5 given the chooser of a zarr2 store"):
        run_store(store, "n5", chooser=chooser)


def test_a_store_run_given_a_chooser_made_with_other_limits_is_refused():
    store, chooser = store_choice(OME, {"requests": 2**40})
    with pytest.raises(ValueError, match="a store run's limits are its chooser's"):
        run_store(store, chooser=chooser)


def test_a_chosen_store_run_given_a_refinement_is_refused():
    store, chooser = store_choice(OME)
    with pytest.raises(ValueError, match="neither `named` nor `refinement`"):
        run_store(store, refinement="ome-zarr", chooser=chooser)


def test_a_document_the_chooser_cannot_read_is_refused_naming_the_store_format(tmp_path):
    (tmp_path / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
    (tmp_path / ".zattrs").write_text("{not json")
    store = open_store(str(tmp_path), URL)
    try:
        with pytest.raises(Rejected, match="the profile could not be chosen") as e:
            chosen_store(store)
    finally:
        store.close()
    assert e.value.format == "zarr2"


def test_a_refined_runs_refusal_names_the_refinement():
    """A Zarr v2 store named OME-Zarr's that declares no OME-NGFF 0.4 is refused as OME-Zarr's."""
    with pytest.raises(Rejected) as e:
        run_store(open_store(str(ZARR2), URL), refinement="ome-zarr")
    assert e.value.format == "ome-zarr"
