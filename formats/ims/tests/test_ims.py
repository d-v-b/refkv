"""The IMS IR: the Rust parser (the layout against src/formats/ims/schema.json, and the walk), the
image projection against the frozen reference (revision 25), the references to the file, every
level's pixels against h5py, and the hostile probes (gen_ims_probes.py, beside this module)."""

import itertools
import json
import subprocess
import sys
from pathlib import Path

import h5py
import hdf5plugin  # noqa: F401  (h5py reads the fixtures' LZ4 through it)
import numpy as np
import paths
import pytest
from ir_helpers import as_the_reference, zarrified
from outputs import built_in, ir_of
from refkv_reference import virtualize  # the frozen reference (ir_helpers)
from refkv_reference.legacy import Output

from refkv._narrow import at, ndarray, sequence, string
from refkv.build import read
from refkv.errors import BudgetExceeded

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


def image_size(group: h5py.Group) -> tuple[int, ...]:
    """A channel's `ImageSizeZ`, `ImageSizeY` and `ImageSizeX`, each an attribute of characters."""
    return tuple(int(b"".join(group.attrs[f"ImageSize{a}"].tolist()).split(b"\0")[0]) for a in "ZYX")


@pytest.mark.parametrize("path", [p for p in IMS if "reject" not in p.name], ids=lambda p: p.name)
def test_every_level_reads_as_h5py_reads_it(path, tmp_path):
    """formats/ims/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#4-output>:
    each level's array, read through zarr-python at each time point and channel, is what h5py
    reads of `/DataSet/ResolutionLevel r/TimePoint t/Channel c/Data`, cropped to the channel's
    image size, of its data type (unallocated chunks read as 0 in both); the filter pipelines and
    the file after a user block that the frozen reference rejects among them."""
    out, root, _ = zarrified(path, tmp_path, "ims")
    levels = sequence(at(root.attrs, "ome", "multiscales", 0, "datasets"))
    with h5py.File(path, "r") as f:
        for r in range(len(levels)):
            array = root.get_array(str(r))
            axes = json.loads(out.bytes_entries[f"{r}/zarr.json"])["dimension_names"]
            sizes = dict(zip(axes, array.shape, strict=True))
            for t, c in itertools.product(range(sizes.get("t", 1)), range(sizes.get("c", 1))):
                group = f[f"DataSet/ResolutionLevel {r}/TimePoint {t}/Channel {c}"]
                z, y, x = image_size(group)
                want = group["Data"][:z, :y, :x]
                want = want.astype(want.dtype.newbyteorder("="))  # zarr-python reads in native byte order
                got = ndarray(array[tuple(t if a == "t" else c if a == "c" else slice(None) for a in axes)])
                assert got.dtype == want.dtype, (r, t, c)
                np.testing.assert_array_equal(got, want if "z" in axes else want[0], err_msg=f"{r} {t} {c}")


@pytest.mark.parametrize(("name", "accepted"), [
    ("ims_amp_times", True),  # time points that are one group: its chunks referenced once each
    ("ims_btree_loop_extra", True),  # a loop where the layout does not read: not described
    ("ims_btree_loop_root", False),
    ("ims_btree_cycle_extra", True),
    ("ims_implicit_extra", True),
    ("ims_fill_size_image", True),  # the walk reads it as the layout does
    ("ims_continuation_loop_extra", True),
    ("ims_continuation_loop_root", False),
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


def test_the_walk_reads_within_its_depth_and_a_shared_group_once(ims_probes):
    # 80 nested groups under Deep (level 1): past the budget's 64 levels the walk refuses, naming
    # it; raised, it reads every object, as the reference's table lists them
    path = ims_probes / "ims_deep_groups.ims"
    with pytest.raises(BudgetExceeded) as e:
        read(str(path))
    assert e.value.limit == "ims.walk_depth"
    assert len(objects(read(str(path), limits={"ims.walk_depth": 100}).ir)) == reference_objects(path)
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


def test_a_color_table_dataset_counts_its_bytes_towards_the_budget(tmp_path):
    """A ColorTable dataset of 4096 bytes whose text ends at a NUL after 6 counts its 4096 bytes, which
    the parser reads, towards `ims.max_color_tables` (formats/ims/spec.md §3
    <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#3-metadata>): at the total of
    the tables read it reads, and one byte less refuses the file, naming the budget."""
    path = tmp_path / "nul.ims"
    path.write_bytes((paths.of("ims").fixtures / "ims_latest_table_color.ims").read_bytes())
    data = np.frombuffer(b"0.000 " + bytes(4090), dtype="S1").reshape(-1, 1)
    with h5py.File(path, "r+") as f:
        del f["DataSetInfo/Channel 10/ColorTable"]
        f["DataSetInfo/Channel 10"].create_dataset("ColorTable", data=data)
    channels = sequence(at(read(str(path)).description, "info", "channels"))
    with h5py.File(path, "r") as f:
        def counted(c: int) -> int:
            g = f[f"DataSetInfo/Channel {c}"]
            return g["ColorTable"].nbytes if isinstance(g.get("ColorTable"), h5py.Dataset) else len(
                string(at(channels[c], "color_table")).encode())
        total = sum(counted(c) for c, ch in enumerate(channels) if at(ch, "color_table") is not None)
    assert at(channels[10], "color_table") == "0.000 "
    assert at(channels[10], "color_table_size") == 4096
    read(str(path), limits={"ims.max_color_tables": total})
    with pytest.raises(BudgetExceeded) as e:
        read(str(path), limits={"ims.max_color_tables": total - 1})
    assert e.value.limit == "ims.max_color_tables"
