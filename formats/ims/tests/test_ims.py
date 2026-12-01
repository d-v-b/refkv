"""The IMS IR: the Rust parser (the layout against src/formats/ims/schema.json, and the walk), the
image projection against the frozen reference (revision 25), the references to the file, and
the hostile probes (gen_ims_probes.py, beside this module)."""

import json
import subprocess
import sys
from pathlib import Path

import h5py
import hdf5plugin  # noqa: F401  (h5py reads the fixtures' LZ4 through it)
import numpy as np
import paths
import pytest
import zarr
from ir_helpers import as_the_reference, zarrified
from outputs import built_in, ir_of
from refkv_reference import virtualize  # the frozen reference (ir_helpers)
from refkv_reference.legacy import Output

from refkv._narrow import string

IMS = sorted(paths.of("ims").fixtures.rglob("*.ims"))


@pytest.fixture(scope="session")
def ims_probes(tmp_path_factory) -> Path:
    """The IMS probes at the tests' sizes (gen_ims_probes.py --small, beside this module)."""
    out = tmp_path_factory.mktemp("ims_probes")
    p = subprocess.run([sys.executable, str(Path(__file__).with_name("gen_ims_probes.py")), str(out), "--small"],
                       cwd=paths.ROOT, capture_output=True, text=True, check=False)
    if p.returncode:
        raise RuntimeError(f"gen_ims_probes.py failed: {p.stderr[-2000:]}")
    return out


# the pipelines the frozen reference rejects, which the profile has presented since
FILTERED = (
    "ims_fletcher32.ims",
    "ims_lz4.ims",
    "ims_shuffle_deflate.ims",
    "ims_shuffle_deflate_fletcher32.ims",
    "ims_shuffle_lz4.ims",
)
# a file after a user block, which the frozen reference rejects and the profile has read since
USER_BLOCK = "ims_user_block.ims"


def same_as_reference(path, tmp_path) -> bool:
    """The IR's output equals the reference's but refkv_source, its IR covers the file, which the
    output references whole; or both reject it. True when accepted."""
    return as_the_reference(path, tmp_path, "ims", named=True) is not None


@pytest.mark.parametrize("path", [p for p in IMS if p.name not in (*FILTERED, USER_BLOCK)], ids=lambda p: p.name)
def test_projects_as_the_reference(path, tmp_path):
    assert same_as_reference(path, tmp_path) == (not path.name.startswith("ims_reject"))


@pytest.mark.parametrize("name", FILTERED)
def test_filter_pipelines_read_as_h5py_reads_them(name, tmp_path):
    path = paths.of("ims").fixtures / name
    _, root, _ = zarrified(path, tmp_path, "ims")
    with h5py.File(path, "r") as f:
        want = f["DataSet/ResolutionLevel 0/TimePoint 0/Channel 0/Data"][:2, :6, :7]
    array = root["0"]
    assert isinstance(array, zarr.Array)
    assert np.array_equal(array[()], want)


def test_a_file_after_a_user_block_reads_as_h5py_reads_it(tmp_path):
    path = paths.of("ims").fixtures / USER_BLOCK
    _, root, _ = zarrified(path, tmp_path, "ims")
    with h5py.File(path, "r") as f:
        want = f["DataSet/ResolutionLevel 0/TimePoint 0/Channel 0/Data"][:3, :6, :7]
    array = root["0"]
    assert isinstance(array, zarr.Array)
    assert np.array_equal(array[()], want)


@pytest.mark.parametrize(("name", "accepted"), [
    ("ims_amp_times", True),  # time points that are one group: its chunks referenced once each
    ("ims_btree_loop_extra", True),  # a loop where the layout does not read: not described
    ("ims_btree_loop_root", False),
    ("ims_btree_cycle_extra", True),
    ("ims_implicit_extra", True),
    ("ims_fill_size_image", True),  # the walk reads it as the layout does
    ("ims_continuation_loop_extra", True),
    ("ims_continuation_loop_root", False),
    ("ims_deep_groups", True),
    ("ims_wide_group", True),
])
def test_probes_decide_as_the_reference(ims_probes, tmp_path, name, accepted):
    assert same_as_reference(ims_probes / f"{name}.ims", tmp_path) == accepted


def objects(ir) -> list[str]:
    """The paths of the IR's objects (formats/ims/source-model.md
    <https://github.com/d-v-b/refkv/blob/main/formats/ims/source-model.md#elements>)."""
    return [p for p in (ir.path(i) for i in range(len(ir))) if p.count("/") == 1 and p.startswith("objects/")]


def reference_objects(path) -> int:
    """The number of objects the frozen reference's object table lists (under its revision's
    source metadata node, vzip_source)."""
    _, out = virtualize(str(path), "https://data.test/x")
    assert isinstance(out, Output)
    return json.loads(out.bytes_entries["vzip_source/objects/parent/zarr.json"])["shape"][0]


def test_the_walk_stops_at_its_depth_and_reads_a_shared_group_once(ims_probes):
    # 80 nested groups under Deep (level 1): levels 0 to 64 are read, so d0 to d62
    path = ims_probes / "ims_deep_groups.ims"
    ir = ir_of(built_in(str(path), "https://data.test/x")[1])
    assert reference_objects(path) - len(objects(ir)) == 80 - 63
    # 2000 hard links to DataSet: one object, as the reference's table has it
    path = ims_probes / "ims_wide_group.ims"
    ir = ir_of(built_in(str(path), "https://data.test/x")[1])
    assert len(objects(ir)) == reference_objects(path)


def test_an_implicit_index_outside_the_image_is_one_range(ims_probes):
    ir = ir_of(built_in(str(ims_probes / "ims_implicit_extra.ims"), "https://data.test/x")[1])
    data = [i for i in range(len(ir)) if ir.path(i).endswith("/data") and ir.kind(i) == 2]
    forms = [json.loads(string(ir.form(i))) for i in data]
    implicit = [(i, f) for i, f in zip(data, forms, strict=True) if "grid" in f["geometry"]]
    assert len(implicit) == 1
    i, f = implicit[0]
    assert f["geometry"] == {"chunk": [4, 6], "size": 2, "grid": [16, 1]}
    # 10 chunks of 4 × 6 allocated over a maximum grid of 16 (maxshape 64 × 6)
    assert ir.extent(i)[1] == 10 * 4 * 6 * 2
