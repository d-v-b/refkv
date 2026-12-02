"""OME-Zarr stores read back through the archive (formats/ome-zarr/spec.md
<https://github.com/d-v-b/refkv/blob/main/formats/ome-zarr/spec.md>), against ome-zarr-models and
zarr-python, the reference readers. Of every accepted fixture store: each OME group of the input is
valid OME-Zarr 0.4 and each OME group of the output valid OME-Zarr 0.5, by the ome-zarr-models
class its members call for; each array reads as zarr-python's own Zarr v2 reader reads it of the
store (formats/zarr2/tests/zarr2_reading.py); and the archive keeps every object of the store.
The hierarchy is python/tests/test_zarrify_ome_zarr_ir.py's."""

import json
import sys
import warnings
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

import paths
import pytest
import zarr
from ir_helpers import store_source_problems
from ome_zarr_models import v04, v05
from outputs import zarrified as zarrify  # the profile output, not the store
from zarr.storage import LocalStore

import refkv.zarr

# the Zarr v2 oracle beside the Zarr v2 tests: an OME-Zarr 0.4 store is a Zarr v2 store
sys.path.insert(0, str(paths.of("zarr2").tests))
from zarr2_reading import zarr_v2_problems

FIXTURES = paths.of("ome-zarr").fixtures
ACCEPTED = sorted(p for p in FIXTURES.iterdir() if p.is_dir() and "reject" not in p.name)
# the members of a group's attributes that make it an OME group
OME = ("multiscales", "omero", "labels", "image-label", "plate", "well", "bioformats2raw.layout")


def models(members: dict, version: ModuleType) -> list[type]:
    """The ome-zarr-models classes of `version` for a group whose OME members are `members`."""
    out = []
    if "plate" in members:
        out.append(version.HCS)
    if "well" in members:
        out.append(version.Well)
    if "image-label" in members:
        out.append(version.ImageLabel)
    elif "multiscales" in members:
        out.append(version.Image)
    if "labels" in members:
        out.append(version.Labels)
    if "bioformats2raw.layout" in members:
        out.append(version.BioFormats2Raw)
    return out


def invalid(open_group: Callable[[str], zarr.Group], groups: dict[str, dict], version: ModuleType) -> list[str]:
    """Each group of `groups` ({path: OME members}) its classes refuse, with why. A class's
    validation warnings do not refuse it."""
    problems = []
    for path, members in sorted(groups.items()):
        for cls in models(members, version):
            with warnings.catch_warnings():
                warnings.simplefilter("ignore")
                try:
                    cls.from_zarr(open_group(path))
                except Exception as e:  # noqa: BLE001 (any refusal, reported with the group)
                    problems.append(f"{path or '/'} {cls.__name__}: {str(e).splitlines()[0][:160]}")
    return problems


def input_groups(store_dir: Path) -> dict[str, dict]:
    """The OME groups of the store: {path: attributes} of each group whose `.zattrs` has an OME member."""
    groups = {}
    for f in store_dir.rglob(".zattrs"):
        if (f.parent / ".zgroup").exists():
            try:
                a = json.loads(f.read_text())
            except ValueError:
                continue
            if isinstance(a, dict) and any(k in a for k in OME):
                groups[f.parent.relative_to(store_dir).as_posix().removeprefix(".")] = a
    return groups


def output_groups(out) -> dict[str, dict]:
    """The OME groups of the output: {path: `ome`} of each group whose attributes have `ome`."""
    groups = {}
    for k, v in out.bytes_entries.items():
        if k.endswith("zarr.json"):
            doc = json.loads(v)
            if doc.get("node_type") == "group" and "ome" in doc.get("attributes", {}):
                groups[k.removesuffix("zarr.json").rstrip("/")] = doc["attributes"]["ome"]
    return groups


@pytest.mark.parametrize("store", ACCEPTED, ids=lambda p: p.name)
def test_the_ome_groups_are_valid_0_4_in_and_0_5_out(store):
    """The store is zarrified as OME-Zarr; its input's OME groups are valid OME-Zarr 0.4 but where
    the output records the store as not OME (formats/ome-zarr/spec.md §2.1
    <https://github.com/d-v-b/refkv/blob/main/formats/ome-zarr/spec.md#21-groups-that-are-not-ome>),
    and its output's are valid OME-Zarr 0.5."""
    fmt, out = zarrify(str(store))
    assert fmt == "ome-zarr"
    own = json.loads(out.bytes_entries["zarr.json"])["attributes"]["refkv_zarrified"].get("ome-zarr", {})
    if "not_ome" not in own:
        local = LocalStore(store, read_only=True)
        assert invalid(lambda p: zarr.open_group(local, path=p, mode="r", zarr_format=2), input_groups(store),
                       v04) == []
    hierarchy = refkv.zarr.store(out.to_store())
    assert invalid(lambda p: zarr.open_group(hierarchy, path=p, mode="r", zarr_format=3), output_groups(out),
                   v05) == []


@pytest.mark.parametrize("store", ACCEPTED, ids=lambda p: p.name)
def test_the_arrays_read_as_zarr_python_reads_the_zarr_v2_store(store, tmp_path):
    """Each array, through the core's Zarr v3 hierarchy and zarr-python's codecs, against
    zarr-python's own Zarr v2 reading of the store: the same data type, shape, values and fill
    value."""
    _, out = zarrify(str(store))
    assert zarr_v2_problems(out, store, tmp_path) == []


@pytest.mark.parametrize("store", ACCEPTED, ids=lambda p: p.name)
def test_every_object_of_the_store_is_kept(store, tmp_path):
    """The archive references each object of the store whole, keeps each other object byte for
    byte under refkv_source/objects/, where no Zarr node opens, and lists exactly the empty objects
    and no ignored key (formats/zarr2/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/zarr2/spec.md#5-other-objects>)."""
    _, out = zarrify(str(store))
    assert store_source_problems(out, store, tmp_path) == []
