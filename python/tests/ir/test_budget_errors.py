"""A limit of refkv's budget that a source passes is an error naming the limit, `BudgetExceeded`,
which the caller handles by raising that limit (`read(..., limits={name: value})`): no limit changes
what refkv reads of a source, so a source read with its limits raised is described as one read with
no limit in the way. The stored arrays' JSON form has no mark of a source left undescribed."""

import json
import pickle

import paths
import pytest
from ir_helpers import budget_tables

from refkv import _core
from refkv.build import read
from refkv.errors import BudgetExceeded, Rejected
from refkv.zarrify import NpySource, Zarr3Store, zarrify, zarrify_store
from refkv.zarrify.__main__ import main

# inputs of each shape of describing (a file, a store whose files are grafted, a file whose parser
# fits its arrays to the chunk map itself, one of several arrays and chains): each format's table of
# budgets names its own (formats/<p>/tests/budgets.json, `ir`), by fixture key
INPUTS = [f"{p}/{name}" for p, b in budget_tables().items() for name in b.get("ir", [])]
# an input that is a file, and one that is a store, for the hosts' entry points
NPY, STORE = "npy/npy_c_float64.npy", "zarr3/zarr3_hierarchy"
# the IR's limits (spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>):
# its records, its elements with every run expanded, the stored arrays' descriptions and their chunk
# map's entries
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


def test_the_formats_name_inputs_past_the_ir_limits():
    """The formats' tables of budgets name inputs that the IR's own limits are tested on."""
    assert INPUTS, "no format's table of budgets names an input of `ir`"


@pytest.mark.parametrize("key", INPUTS)
def test_the_stored_arrays_have_no_undescribed_mark(key):
    """A source is described in full or refused, so the JSON form names no source left undescribed."""
    assert "undescribed" not in json.loads(stored(key))


# refkv's own limits, as a name of none is refused with them
OWN = ", ".join(n for n in _core.LIMITS if "." not in n)


def test_the_core_reports_the_first_bad_name_by_name_then_the_first_bad_value():
    """Of several limits the core is given, the first name of no limit by name is reported, and only
    with every name known, the first value out of range: the same one whatever the mapping's order."""
    for given in ({"zz": 1, "rows": -1, "aa": 1}, {"aa": 1, "rows": -1, "zz": 1}):
        with pytest.raises(ValueError, match=r'^no limit "aa": '):
            _core.StoreRun("zarr3", [("zarr.json", 10)], 4, limits=given)
    with pytest.raises(ValueError, match=r'^the limit "objects" is -2, not an integer'):
        _core.StoreRun("zarr3", [("zarr.json", 10)], 4, limits={"rows": -1, "objects": -2})


def test_a_limit_of_no_name_refkv_has_is_refused():
    """The core's message: refkv's own limits, the rule a profile's follow, and the closest names;
    for a name of a profile's, that profile's limits alone."""
    with pytest.raises(ValueError, match="no limit") as e:
        stored(NPY, limits={"row": 10})
    assert str(e.value) == (f'no limit "row": refkv\'s own limits are {OWN}, and a profile\'s are named after it, '
                            '<profile>.<name>; did you mean "rows"?')
    with pytest.raises(ValueError, match="no limit") as e:
        stored(NPY, limits={"tiff.max_ifd": 10})
    assert str(e.value).startswith('no limit "tiff.max_ifd": the profile tiff\'s limits are tiff.max_ifds, ')
    assert '; did you mean "tiff.max_ifds", ' in str(e.value)
    with pytest.raises(ValueError, match='no limit "1": refkv'):  # a name that is not a string, as written
        stored(NPY, limits={1: 10})


def test_zarrify_takes_limits_for_a_named_input_and_a_store():
    """`limits` beside a source or store instance, and on `zarrify_store`, are the run's: at 1 the
    input is refused naming the limit, raised it is zarrified."""
    npy, store = str(paths.fixture(NPY)), str(paths.fixture(STORE))
    url = "https://example.test/z/"
    calls = [lambda limits: zarrify(NpySource(npy), limits=limits),
             lambda limits: zarrify(Zarr3Store(store, url=url), limits=limits),
             lambda limits: zarrify_store(store, url, limits=limits)]
    for call in calls:
        with pytest.raises(BudgetExceeded) as e:
            call({"rows": 1})
        assert e.value.limit == "rows"
        assert call({"rows": 2**62}).info


def test_budget_exceeded_pickles_with_its_limit():
    """A worker's error reaches its caller whole (`BaseException` pickles its arguments alone)."""
    sent = BudgetExceeded("budget: more than 1 chunk map entries", limit="rows", format="npy")
    e = pickle.loads(pickle.dumps(sent))  # noqa: S301 (a value the test made)
    assert (type(e), str(e), e.limit, e.format) == (BudgetExceeded, str(sent), "rows", "npy")


def test_a_limit_that_is_no_integer_is_refused():
    with pytest.raises(ValueError, match="rows not a whole number"):
        stored(NPY, limits={"rows": True})


def test_a_negative_limit_is_refused():
    with pytest.raises(ValueError, match="rows"):
        stored(NPY, limits={"rows": -1})


def test_the_limits_are_those_the_core_names():
    """The IR's four come first among every limit the core names (refkv's own, then each profile's,
    `<profile>.<name>`; python/tests/ir/test_format_budgets.py covers the rest)."""
    assert _core.LIMITS[:len(LIMITS)] == LIMITS


def test_the_cli_sets_a_limit_and_says_how_to_raise_one_passed(tmp_path, capsys):
    """`refkv zarrify ... --limit NAME=N`: an input past it is rejected (status 3), the message
    naming the limit and the flag that raises it; raised, the input is zarrified."""
    path = str(paths.fixture(NPY))
    assert main([path, str(tmp_path / "a.vzip"), "--limit", "rows=1"]) == 3
    err = capsys.readouterr().err
    assert 'limit "rows"' in err
    assert "--limit rows=N raises it" in err
    raised = ["--limit", f"rows={2**62}", "--limit", f"records={2**62}"]
    assert main([path, str(tmp_path / "b.vzip"), *raised]) == 0


def test_the_cli_refuses_a_limit_without_a_value(tmp_path, capsys):
    assert main([str(paths.fixture(NPY)), str(tmp_path / "a.vzip"), "--limit"]) == 2
    assert "--limit needs NAME=N" in capsys.readouterr().err


def test_the_cli_refuses_a_limit_of_no_name_refkv_has(tmp_path, capsys):
    """The core's message, which names refkv's own limits and not every profile's, as the usage does."""
    assert main([str(paths.fixture(NPY)), str(tmp_path / "a.vzip"), "--limit", "chunk_map=3"]) == 2
    err = capsys.readouterr().err
    assert f'--limit \'chunk_map=3\': no limit "chunk_map": refkv\'s own limits are {OWN}, ' in err
    assert "tiff.max_ifds" not in err


@pytest.mark.parametrize("value", ["-1", str(2**64), "\u00b2"])
def test_the_cli_refuses_a_limit_that_is_not_a_whole_number(tmp_path, capsys, value):
    """Not a whole number below 2^64 in ASCII digits: negative, too large, or digits int() refuses."""
    assert main([str(paths.fixture(NPY)), str(tmp_path / "a.vzip"), "--limit", f"rows={value}"]) == 2
    assert "not NAME=N" in capsys.readouterr().err


def test_the_cli_refuses_a_limit_given_twice(tmp_path, capsys):
    args = ["--limit", "rows=1", "--limit", "rows=2"]
    assert main([str(paths.fixture(NPY)), str(tmp_path / "a.vzip"), *args]) == 2
    assert "--limit rows given twice" in capsys.readouterr().err


def test_a_linked_file_past_a_limit_refuses_the_file_that_links_it(tmp_path):
    """A limit the named file is within and the file its external link names passes: the read is
    refused, naming the limit, and the linked file is not left out; raised, both are read."""
    h5py = pytest.importorskip("h5py")
    alone = tmp_path / "alone"
    alone.mkdir()
    with h5py.File(tmp_path / "b.h5", "w") as f:
        for k in range(200):
            f.create_dataset(f"d{k}", data=[k])
    for where in (tmp_path, alone):  # the named file, and a copy whose link names no file there
        with h5py.File(where / "a.h5", "w") as f:
            f["b"] = h5py.ExternalLink("b.h5", "/")
    named, linked = (len(read(str(p)).ir) for p in (alone / "a.h5", tmp_path / "b.h5"))
    limit = linked // 2
    assert named < limit
    a, scope = str(tmp_path / "a.h5"), str(tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        read(a, scope=scope, limits={"records": limit})
    assert e.value.limit == "records"
    full = read(a, scope=scope).ir.stored_arrays_json()
    assert read(a, scope=scope, limits={"records": 2**62}).ir.stored_arrays_json() == full
    assert len(json.loads(full)["arrays"]) == 200


def test_a_linked_file_is_followed_by_the_default_limits_and_refused_past_a_lower_one(tmp_path):
    """spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>,
    "Bounds read around": a file an external link names whose strings are within the default
    `hdf5.max_strings` is followed, and past a lower limit the caller set refuses the read, naming
    it; one past the default is not followed, whatever the limit."""
    h5py = pytest.importorskip("h5py")
    np = pytest.importorskip("numpy")
    for name, count in (("few", 2), ("many", 2**20 + 1)):
        (tmp_path / name).mkdir()
        with h5py.File(tmp_path / name / "b.h5", "w") as f:
            # chunks never written: the strings count by the shape, before any is read
            f.create_dataset("s", shape=(count,), dtype=h5py.string_dtype(), chunks=(1,))
            if name == "few":
                f["s"][:] = np.array(["x", "y"], dtype=object)
        with h5py.File(tmp_path / name / "a.h5", "w") as f:
            f["b"] = h5py.ExternalLink("b.h5", "/")

    def entries(name: str, **limits: int) -> dict:
        where = tmp_path / name
        return dict(zarrify(str(where / "a.h5"), scope=str(where), limits=limits or None).mapping)

    few = entries("few")
    assert "b/zarr.json" in few
    assert "b/s/zarr.json" in few
    with pytest.raises(BudgetExceeded) as e:
        entries("few", **{"hdf5.max_strings": 1})
    assert e.value.limit == "hdf5.max_strings"
    assert entries("few", **{"hdf5.max_strings": 2**62}) == few
    for limits in ({}, {"hdf5.max_strings": 2**62}):
        # the linked file's root is not presented: the link is not followed
        assert "b/zarr.json" not in entries("many", **limits)


def test_choosing_a_store_profile_reads_within_the_limits(tmp_path):
    """The store chooser reads the documents its detectors test within the caller's limits, as the
    run does: an OME-NGFF 0.4 image whose root attributes nest past the default depth is OME-Zarr's
    with `json_depth` raised, and below the nesting it is refused naming the limit and the store
    format the root keys chose."""
    deep = "[" * 300 + "]" * 300
    axes = [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]
    level = {"path": "0", "coordinateTransformations": [{"type": "scale", "scale": [1, 1]}]}
    multiscales = json.dumps([{"version": "0.4", "axes": axes, "datasets": [level]}])
    (tmp_path / ".zgroup").write_text('{"zarr_format": 2}')
    (tmp_path / ".zattrs").write_text(f'{{"pad": {deep}, "multiscales": {multiscales}}}')
    (tmp_path / "0").mkdir()
    (tmp_path / "0" / ".zarray").write_text(json.dumps({"zarr_format": 2, "shape": [4, 4], "chunks": [2, 2],
                                                        "dtype": "|u1", "order": "C", "compressor": None,
                                                        "fill_value": 0, "filters": None}))
    assert read(str(tmp_path), limits={"json_depth": 400}).profile == "ome-zarr"
    with pytest.raises(BudgetExceeded) as e:
        read(str(tmp_path), limits={"json_depth": 8})
    assert (e.value.limit, e.value.format) == ("json_depth", "zarr2")
