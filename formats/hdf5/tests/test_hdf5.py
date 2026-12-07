"""The HDF5 profile (formats/hdf5/spec.md
<https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md>) against h5py, the independent
reader: every dataset of every accepted fixture (formats/hdf5/fixtures) is presented at its path with
the values h5py reads, or listed in its group's `unpresented` with the reason the fixture plants;
each NWB fixture, opened by hdmf-zarr's NWBZarrIO through refkv.zarr, is the NWBFile pynwb's
NWBHDF5IO reads from the source. The rejected fixtures are test_rejects.py's."""

import json
import math
import threading
import warnings

import h5netcdf
import h5py
import hdf5plugin  # noqa: F401  (h5py reads the fixtures' third-party filters through it)
import numpy as np
import paths
import pytest
import xarray as xr
import zarr
from hdmf_zarr.nwb import NWBZarrIO
from pynwb import NWBHDF5IO
from virtualizarr.manifests import ChunkManifest, ManifestArray, ManifestGroup
from zarr.core.metadata import ArrayV3Metadata

import refkv.zarr
from refkv._narrow import mapping, number, sequence
from refkv.errors import BudgetExceeded
from refkv.ir import sniff
from refkv.zarrify import Hdf5Source, Rejected, zarrify

USER_BLOCKS = {"hdf5_user_block_512.h5": 512, "hdf5_user_block_1024.h5": 1024, "hdf5_user_block_4096.h5": 4096}
ACCEPTED = sorted(p for p in paths.of("hdf5").fixtures.iterdir()
                  if p.suffix in (".h5", ".nwb") and "reject" not in p.name)

# the objects each fixture holds that the hierarchy does not present, by path, with the reason
UNPRESENTED = {
    "hdf5_attributes.h5": {"__reserved": "name", "bad\u00ffname": "name", "named_type": "named_datatype",
                           "refkv_source": "reserved"},
    "hdf5_compounds.h5": {"gap": "datatype", "mixed_order": "datatype"},
    "hdf5_layouts.h5": {"external": "external_storage", "null": "null_dataspace", "virtual": "layout"},
    "hdf5_external.h5": {"absent_file": "external_storage", "past_the_end": "external_storage",
                         "linked_references": "external_reference",
                         "linked_group/references": "external_reference"},
    "hdf5_masks.h5": {
        "bitshuffle_skipped": "filter_mask",
        "deflate_skipped_short": "filter_mask",
        "shuffle_skipped": "filter_mask",
    },
    "hdf5_third_party.h5": {"bitshuffle_zstd": "filter", "strings_lz4": "filter"},
    "hdf5_netcdf4.h5": {"depth": "dimension_only", "x": "dimension_only"},
    "hdf5_links_earliest.h5": {"region": "datatype"},
    "hdf5_links_latest.h5": {"region": "datatype"},
}


def opened(path) -> tuple[zarr.Group, dict]:
    store = zarrify(str(path))
    return zarr.open_group(refkv.zarr.store(store), mode="r"), store.info


def own(node) -> dict:
    return node.attrs.get("refkv_zarrified", {}).get("hdf5", {})


def unpresented(root: zarr.Group) -> dict[str, str]:
    """Every group's `unpresented`, by path."""
    out = {}
    groups = [("", root), *((p, g) for p, g in root.groups())]
    stack = list(groups)
    seen = set()
    while stack:
        prefix, g = stack.pop()
        if prefix in seen:
            continue
        seen.add(prefix)
        for name, why in own(g).get("unpresented", {}).items():
            out[f"{prefix}/{name}".lstrip("/")] = why
        stack.extend((f"{prefix}/{n}".lstrip("/"), c) for n, c in g.groups())
    return out


def h5_value(d: h5py.Dataset):
    """A dataset's values as the hierarchy presents them: strings decoded, references as
    objects, fixed-length strings as their bytes with a trailing axis."""
    s = h5py.check_string_dtype(d.dtype)
    if s is not None and s.length is None:
        return np.asarray(d.asstr()[()], dtype=object)
    if d.dtype.kind == "S":
        return np.frombuffer(np.ascontiguousarray(d[()]).tobytes(), "u1").reshape(*d.shape, d.dtype.itemsize)
    return d[()]


def same_records(f: h5py.File, want: np.ndarray, got: np.ndarray) -> bool:
    for name in want.dtype.names or ():
        w, g = np.ravel(want[name]), np.ravel(got[name])
        if w.dtype.kind == "O":
            def text(v):
                if isinstance(v, h5py.Reference):
                    return f[v].name if v else ""
                return v.decode() if isinstance(v, bytes) else v
            w = np.asarray([text(v) for v in w], dtype=object)
            g = np.asarray(g, dtype=object)
        if not np.array_equal(w, g):
            return False
    return True


@pytest.mark.parametrize("path", ACCEPTED, ids=lambda p: p.name)
def test_datasets_are_what_h5py_reads(path, monkeypatch):
    monkeypatch.chdir(path.parent)  # HDF5 finds external storage from the working directory
    root, info = opened(path)
    assert info["format"] == "hdf5"
    assert unpresented(root) == UNPRESENTED.get(path.name, {})
    with h5py.File(path, "r") as f:
        def visit(name, obj):
            if not isinstance(obj, h5py.Dataset) or isinstance(name, bytes) or name in UNPRESENTED.get(path.name, {}):
                return
            z = root[name]
            assert isinstance(z, zarr.Array), name
            assert z.shape == (*obj.shape, obj.dtype.itemsize) if obj.dtype.kind == "S" else z.shape == obj.shape, name
            got = z[()]
            if h5py.check_ref_dtype(obj.dtype) is not None:
                # the same objects as h5py's references, by the canonical paths
                for r, p in zip(np.ravel(obj[()]), np.ravel(np.asarray(got, dtype=object)), strict=True):
                    assert (f[p] == f[r]) if r else p == "", name
                assert z.attrs["_DTYPE"] == "object_reference", name
                return
            want = h5_value(obj)
            if obj.dtype.names:
                assert same_records(f, want, np.asarray(got)), name
                return
            got = np.asarray(got, dtype=object) if want.dtype.kind == "O" else np.asarray(got)
            assert np.array_equal(want, got, equal_nan=obj.dtype.kind == "f"), name
        f.visititems(visit)


def test_attributes_and_links_are_hdmf_zarr_members():
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_links_earliest.h5")
    assert root.attrs["main"] == {"_REFERENCE": {"source": ".", "path": "/acquisition/alias"}}
    assert root.attrs["pair"] == [{"_REFERENCE": {"source": ".", "path": "/general/devices/probe"}},
                                  {"_REFERENCE": {"source": ".", "path": "/acquisition/alias"}}]
    assert own(root)["unpresented_attributes"] == {"region_attribute": "datatype"}
    es = root["acquisition/es"]
    assert es.attrs["_LINKS"] == [{"name": "dangling", "source": ".", "path": "/nowhere"},
                                  {"name": "device", "source": ".", "path": "/general/devices/probe"},
                                  {"name": "relative", "source": ".", "path": "data"}]
    assert own(es)["external_links"] == [{"name": "external", "type": 64, "file": "other.h5", "path": "/a/b"}]
    # the second hard link to /acquisition/data: its canonical path is /acquisition/alias
    assert root["acquisition"].attrs["_LINKS"] == [{"name": "data", "source": ".", "path": "/acquisition/alias"}]
    a = opened(paths.of("hdf5").fixtures / "hdf5_attributes.h5")[0]["attrs"].attrs
    names = ("int", "uint64_big", "float", "array", "text", "texts", "fixed", "latin1", "bool", "empty",
             "compound", "nan_text")
    assert {k: a[k] for k in names} == {
        "int": -3, "uint64_big": 2**63 + 5, "float": 0.1, "array": [[0, 1, 2], [3, 4, 5]],
        "text": "vlen text", "texts": ["a", "é", ""], "fixed": "fixed", "latin1": {"latin1": "café"}, "bool": True,
        "empty": None, "compound": {"i": 1, "f": 2.5}, "nan_text": "NaN"}
    assert own(opened(paths.of("hdf5").fixtures / "hdf5_attributes.h5")[0]["attrs"])["unpresented_attributes"] == {
        "_LINKS": "reserved", "refkv_zarrified": "reserved", "sequence": "datatype"}
    big = opened(paths.of("hdf5").fixtures / "hdf5_attributes.h5")[0]
    assert "big" not in big["big"].attrs
    assert own(big["big_and_small"])["unpresented_attributes"] == {"big": "budget"}
    assert big["big_and_small"].attrs["small"] == 1


def test_float_attributes_read_as_h5py_reads_them():
    """The archive holds a float attribute that JSON has no number for as a string; refkv.zarr
    decodes it where the node's datatypes record a float (a string "NaN" stays a string)."""
    path = paths.of("hdf5").fixtures / "hdf5_attributes.h5"
    store = zarrify(str(path))
    held = mapping(mapping(json.loads(store.get("attrs/zarr.json") or b"{}"))["attributes"])
    assert [held[k] for k in ("nan", "floats", "half_nan", "compound_inf", "nan_text")] == [
        "NaN", ["0x7fc00001", "-Infinity", "0x80000000", 1.0], "0xfe00", {"f": "Infinity", "s": "NaN"}, "NaN"]
    a = zarr.open_group(refkv.zarr.store(store), mode="r")["attrs"].attrs

    def same(got: float, want: float) -> bool:  # NaN as NaN, -0 as -0
        if math.isnan(got) or math.isnan(want):
            return math.isnan(got) and math.isnan(want)
        return got == want and math.copysign(1, got) == math.copysign(1, want)

    with h5py.File(path, "r") as f:
        want = f["attrs"].attrs
        for name in ("nan", "floats", "half_nan"):
            got = [number(v) for v in sequence(a[name])] if name == "floats" else [number(a[name])]
            assert all(same(g, w) for g, w in zip(got, np.ravel(want[name]).astype(float).tolist(), strict=True)), name
        assert a["compound_inf"] == {"f": math.inf, "s": "NaN"} == {"f": float(want["compound_inf"]["f"]), "s": "NaN"}
    assert a["nan_text"] == "NaN"


def test_fill_values_past_2_to_the_53_are_exact_json_integers():
    """An integer fill value past 2^53 in magnitude, of the data type or of an enumeration's base
    or a compound's member, is a JSON integer, exact, as Zarr v3 writes it (formats/hdf5/spec.md §3
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>); h5py reads the
    unallocated chunks as it (test_datasets_are_what_h5py_reads)."""
    store = zarrify(str(paths.of("hdf5").fixtures / "hdf5_big_fills.h5"))
    fills = {name: mapping(json.loads(store.get(f"{name}/zarr.json") or b"{}"))["fill_value"]
             for name in ("int64", "enum_u64", "compound")}
    assert fills == {"int64": -(2**60), "enum_u64": 2**60, "compound": {"i": 2**60, "f": 1.5}}


def test_a_netcdf_fill_value_is_xarray_s_integer():
    """A `_FillValue` attribute of one integer of an integer dataset is xarray's integer, exactly,
    past 2^53 too, and one the dataset's type does not have (300 of a uint8 dataset), which xarray
    reads as it is, where it refuses the attribute's list; and a float's integral value, every digit,
    past 2^127 too (formats/hdf5/spec.md §6
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>)."""
    float_max = int(np.finfo("<f4").max)  # 340282346638528859811704183484516925440
    for name, key, want in [("hdf5_big_fills.h5", "int64", -(2**60)), ("hdf5_fill_out_of_range.h5", "uint8", 300),
                            ("hdf5_fill_out_of_range.h5", "int32", float_max)]:
        store = zarrify(str(paths.of("hdf5").fixtures / name))
        attrs = mapping(mapping(json.loads(store.get(f"{key}/zarr.json") or b"{}"))["attributes"])
        assert attrs["_FillValue"] == want, name
        assert type(attrs["_FillValue"]) is int, name  # every digit, not a float's notation


@pytest.mark.parametrize("path", [p for p in ACCEPTED if p.suffix == ".nwb"], ids=lambda p: p.name)
def test_nwb_files_read_as_pynwb_reads_the_source(path):
    store = zarrify(str(path))
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        with NWBZarrIO(refkv.zarr.store(store), "r") as zio, NWBHDF5IO(path, "r") as hio:
            a, b = zio.read(), hio.read()
            for name in ("identifier", "session_description", "session_start_time"):
                assert getattr(a, name) == getattr(b, name), name
            assert sorted(a.acquisition) == sorted(b.acquisition)
            assert sorted(a.stimulus_template) == sorted(b.stimulus_template)
            for k, x in a.stimulus_template.items():
                got, want = number(x.rate), number(b.stimulus_template[k].rate)
                assert got == want or (math.isnan(got) and math.isnan(want)), k
            for k, x in a.acquisition.items():
                assert np.array_equal(np.asarray(x.data[:]), np.asarray(b.acquisition[k].data[:])), k
            assert sorted(a.processing) == sorted(b.processing)
            for table in ("electrodes", "units", "trials"):
                x, y = getattr(a, table), getattr(b, table)
                assert (x is None) == (y is None), table
                if x is not None:
                    assert list(x.colnames) == list(y.colnames), table
                    assert len(x) == len(y), table
            if b.electrodes is not None:
                assert list(a.electrodes["location"][:]) == list(b.electrodes["location"][:])
                assert [g.name for g in a.electrodes["group"][:]] == [g.name for g in b.electrodes["group"][:]]
                es = a.acquisition["raw"]
                assert es.electrodes.table is a.electrodes
            if b.trials is not None:
                # a compound with a reference member: hdmf-zarr's records
                # (each row a list of its references, as both readers give it)
                def rows(t):
                    return [[(r.idx_start, r.count, r.timeseries.name) for r in row] for row in t["timeseries"][:]]
                assert rows(a.trials) == rows(b.trials)
            if b.units is not None:
                assert [list(s) for s in a.units["spike_times"][:]] == [list(s) for s in b.units["spike_times"][:]]
            for name, mod in b.processing.items():
                assert sorted(a.processing[name].data_interfaces) == sorted(mod.data_interfaces)
            if "ophys" in b.processing:
                ps = a.processing["ophys"]["ImageSegmentation"]["PlaneSegmentation"]
                want = b.processing["ophys"]["ImageSegmentation"]["PlaneSegmentation"]
                def masks(t):
                    return [list(map(tuple, m)) for m in t["pixel_mask"][:]]
                assert masks(ps) == masks(want)


def test_the_summary_names_an_nwb_file():
    _, info = opened(paths.of("hdf5").fixtures / "nwb_ophys.nwb")
    assert info["nwb"]["version"] == "2.11.0"
    assert set(info["nwb"]["namespaces"]) == {"core", "hdmf-common", "hdmf-experimental"}
    assert info["unpresented"] == {}


def test_an_imaris_file_is_the_ims_profiles():
    _, info = opened(paths.of("ims").fixtures / "ims_earliest_uint16_deflate.ims")
    assert info["format"] == "ims"


def test_external_links_and_storage_read_as_h5py_reads_them(monkeypatch):
    path = paths.of("hdf5").fixtures / "hdf5_external.h5"
    monkeypatch.chdir(path.parent)  # HDF5 finds external storage from the working directory
    root, _ = opened(path)
    assert own(root)["siblings"] == ["hdf5_external_a.bin", "hdf5_external_b.bin", "hdf5_external_target.h5"]
    with h5py.File(path, "r") as f:
        for name in ("own", "spread", "linked_dataset", "linked_group/chunked"):
            assert np.array_equal(root[name][()], f[name][()]), name  # pyrefly: ignore
        assert [root["linked_group/strings"][i] for i in range(2)] == ["one", "two"]  # pyrefly: ignore
    assert own(root["linked_group"])["external"] == {"file": "hdf5_external_target.h5", "path": "/g"}
    assert own(root["spread"])["external_storage"][1][0] == "hdf5_external_b.bin"


def test_what_a_linked_file_cannot_give_stays_recorded():
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_external.h5")
    linked = {link["name"] for link in own(root)["external_links"]}
    assert {"dangling", "absolute", "not_hdf5", "no_target"} <= linked
    for name in ("dangling", "absolute", "not_hdf5", "no_target"):
        assert name not in root


def test_a_linked_file_follows_no_further():
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_external.h5")
    group = root["linked_group"]
    assert "far" not in group
    assert [link["name"] for link in own(group)["external_links"]] == ["far"]
    assert own(group)["unpresented_attributes"]["self"] == "external_reference"


def rooted_at(path, member: str, out) -> None:
    """The file `path` (a superblock of version 0), its root object the object `member` of it."""
    with h5py.File(path, "r") as f:
        address = h5py.h5o.get_info(f[member].id).addr  # pyrefly: ignore
    data = bytearray(path.read_bytes())
    data[64:72] = address.to_bytes(8, "little")
    out.write_bytes(data)


def test_a_link_to_a_file_whose_root_is_no_group_stays_recorded(tmp_path):
    with h5py.File(tmp_path / "group.h5", "w", libver="earliest") as f:
        f["g/x"] = np.arange(3)
        f["d"] = np.arange(4)
        f["t"] = np.dtype("<i4")
        f.create_dataset("r", data=[f["d"].ref], dtype=h5py.ref_dtype)
    rooted_at(tmp_path / "group.h5", "d", tmp_path / "dataset.h5")
    rooted_at(tmp_path / "group.h5", "t", tmp_path / "datatype.h5")
    rooted_at(tmp_path / "group.h5", "r", tmp_path / "references.h5")
    with h5py.File(tmp_path / "named.h5", "w", libver="earliest") as f:
        for name in ("group", "dataset", "datatype", "references"):
            f[name] = h5py.ExternalLink(f"{name}.h5", "/")
    root, _ = opened(tmp_path / "named.h5")
    assert sorted(root.group_keys()) == ["group"]
    assert list(root.array_keys()) == []
    assert np.array_equal(root["group/g/x"][()], np.arange(3))  # pyrefly: ignore
    assert [link["name"] for link in own(root)["external_links"]] == ["dataset", "datatype", "group", "references"]
    assert "unpresented" not in own(root)  # a link not followed is recorded among the links alone


def test_a_file_named_as_hdf5_is_read_as_hdf5_with_the_files_it_links(tmp_path):
    """A file IMS's test claims, named as this profile's input, is read as HDF5 (formats/hdf5/spec.md
    §8.1 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#81-choosing-the-profile>), its
    named file too when an external link makes the read a store run, which follows the link."""
    with h5py.File(tmp_path / "other.h5", "w") as f:
        f["x"] = np.arange(3.0)
    with h5py.File(tmp_path / "a.h5", "w") as f:
        f.create_group("DataSet").create_group("ResolutionLevel 0")
        f["ext"] = h5py.ExternalLink("other.h5", "x")
    with pytest.raises(Rejected, match="TimePoint 0"):  # unnamed, the IMS profile reads it
        zarrify(str(tmp_path / "a.h5"))
    store = zarrify(Hdf5Source(str(tmp_path / "a.h5")))
    assert store.info["format"] == "hdf5"
    assert np.array_equal(zarr.open_array(refkv.zarr.store(store), path="ext", mode="r")[...], np.arange(3.0))


def test_the_walk_reads_objects_as_many_links_deep_as_its_budget(tmp_path):
    """No object more than `hdf5.walk_depth` links deep (formats/hdf5/spec.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>): a file whose deepest
    group is 3 links from the root reads at 3 and above; at 2 it refuses, naming the budget."""
    with h5py.File(tmp_path / "a.h5", "w") as f:
        f.create_group("g0/g1/g2")
    path = str(tmp_path / "a.h5")
    full = zarrify(path)
    for value in (3, 4):
        assert dict(zarrify(path, limits={"hdf5.walk_depth": value}).mapping) == dict(full.mapping)
    with pytest.raises(BudgetExceeded, match="objects more than 2 links deep") as e:
        zarrify(path, limits={"hdf5.walk_depth": 2})
    assert e.value.limit == "hdf5.walk_depth"


def deep_compound(levels: int) -> np.dtype:
    """A compound `levels` levels deep, each of one member `a`, of one byte."""
    dt = np.dtype("i1")
    for _ in range(levels):
        dt = np.dtype([("a", dt)])
    return dt


def on_small_stack(run):
    """What `run()` returns or raises, on a thread whose stack is 2 MiB."""
    out: dict = {}

    def target() -> None:
        try:
            out["value"] = run()
        except Exception as x:  # noqa: BLE001 (given to the test's thread)
            out["error"] = x

    before = threading.stack_size(2 << 20)
    try:
        thread = threading.Thread(target=target)
        thread.start()
    finally:
        threading.stack_size(before)
    thread.join()
    if "error" in out:
        raise out["error"]
    return out["value"]


RAISED = {"hdf5.max_datatype_depth": 2**62}


@pytest.mark.parametrize("linked", [False, True])
def test_a_datatype_nested_past_the_default_depth_reads_as_deep_with_the_budget_raised(tmp_path, linked):
    """A dataset and an attribute of a compound nested 4000 levels deep (formats/hdf5/spec.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#83-checks>): at the defaults the
    file refuses, naming `hdf5.max_datatype_depth`; with it raised, the file reads as deep, on a
    thread whose stack is 2 MiB, alone or with a file it links (a store run): each dataset's data type
    nests 4000 structs deep, and each attribute's value 4000 members deep."""
    levels = 4_000
    dt = deep_compound(levels)
    path = str(tmp_path / "deep.h5")
    with h5py.File(path, "w", libver="latest") as f:
        f.create_dataset("d", data=np.zeros(2, dtype=dt))
        f.attrs.create("x", np.zeros((), dtype=dt))
        if linked:
            f["ext"] = h5py.ExternalLink("other.h5", "/")
    if linked:
        with h5py.File(tmp_path / "other.h5", "w", libver="latest") as f:
            f.create_dataset("e", data=np.zeros(2, dtype=dt))
            f.attrs.create("y", np.zeros((), dtype=dt))
    source = Hdf5Source(path) if linked else path
    with pytest.raises(BudgetExceeded) as e:
        zarrify(source)
    assert e.value.limit == "hdf5.max_datatype_depth"
    mapping = on_small_stack(lambda: dict(zarrify(source, limits=RAISED).mapping))
    struct = '{"name":"struct","configuration":{"fields":[{"name":"a","data_type":'
    assert mapping["d/zarr.json"].decode().count(struct) == levels
    assert mapping["zarr.json"].decode().count('{"a":') == levels
    if linked:
        assert mapping["ext/e/zarr.json"].decode().count(struct) == levels
        assert mapping["ext/zarr.json"].decode().count('{"a":') == levels


def test_a_dataset_after_a_deep_datatype_refuses_with_the_budget_raised(tmp_path):
    """A file whose compound nests 3000 levels deep, with `hdf5.max_datatype_depth` raised, and
    whose later dataset's data lies outside the file refuses, giving that reason, on a thread whose
    stack is 2 MiB."""
    path = tmp_path / "deep.h5"
    with h5py.File(path, "w", libver="latest") as f:
        f.create_dataset("d", data=np.zeros(2, dtype=deep_compound(3_000)))
        z = f.create_dataset("z", data=np.ones(4096, dtype="u1"))
        end = z.id.get_offset() + 100
    with open(path, "r+b") as file:
        file.truncate(end)
    with pytest.raises(Rejected, match="/z: its data lies outside the file"):
        on_small_stack(lambda: zarrify(str(path), limits=RAISED))


@pytest.mark.parametrize("value", [0x01, 0xFF])
@pytest.mark.parametrize("name", ["ims_latest_many_channels.ims", "ims_reject_fill_value.ims"])
def test_a_root_whose_continuation_message_is_lost_is_rejected(name, value, tmp_path):
    """The root object header's first message is a continuation, whose block makes the root a group:
    with its type changed, the root has neither a symbol table nor a link info message."""
    data = bytearray((paths.of("ims").fixtures / name).read_bytes())
    assert data[56] == 0x10
    data[56] = value
    (tmp_path / name).write_bytes(data)
    with pytest.raises(Rejected, match=r"^/: object at 48 is not a group$"):
        zarrify(str(tmp_path / name))


def test_a_file_that_names_no_sibling_stays_a_file_input():
    assert "siblings" not in own(opened(paths.of("hdf5").fixtures / "hdf5_numbers.h5")[0])


@pytest.mark.parametrize(("name", "size"), USER_BLOCKS.items())
def test_a_user_block_is_recorded_and_its_file_sniffed(name, size):
    path = paths.of("hdf5").fixtures / name
    root, _ = opened(path)
    assert own(root)["user_block"] == size
    head = path.read_bytes()
    # the host's two reads: a superblock past the first takes the second
    assert sniff(head[:552]) == ("hdf5" if size == 512 else None)
    assert sniff(head[:65600]) == "hdf5"


def test_a_file_without_a_user_block_records_none():
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_numbers.h5")
    assert "user_block" not in own(root)


def test_a_netcdf4_file_reads_as_its_dimensions_and_coordinates():
    path = paths.of("hdf5").fixtures / "hdf5_netcdf4.h5"
    store = refkv.zarr.store(zarrify(str(path)))
    for group in (None, "inner"):
        want = xr.open_dataset(path, engine="h5netcdf", group=group, decode_cf=False)
        got = xr.open_zarr(store, group=group, consolidated=False, zarr_format=3, decode_cf=False)
        renamed = {str(n): str(n).removeprefix("_nc4_non_coord_") for n in got.variables}
        got = got.rename_vars(renamed)
        assert set(got.variables) == set(want.variables)
        assert set(got.indexes) == set(want.indexes)
        for name, variable in want.variables.items():
            assert got[name].dims[:variable.ndim] == variable.dims, name
            if variable.dtype.kind != "S":
                assert np.array_equal(got[name].values, variable.values), name
                assert got[name].attrs.get("_FillValue") == variable.attrs.get("_FillValue"), name


def test_a_netcdf4_file_decodes_as_xarray_decodes_it():
    path = paths.of("hdf5").fixtures / "hdf5_netcdf4.h5"
    want = xr.open_dataset(path, engine="h5netcdf")
    got = xr.open_zarr(refkv.zarr.store(zarrify(str(path))), consolidated=False, zarr_format=3)
    for name in ("sst", "counts", "time"):
        if name == "time":
            assert np.array_equal(got[name].values, want[name].values), name
        else:  # JSON keeps no float32, so that a scaled variable may decode as float64
            assert np.allclose(got[name].values, want[name].values, equal_nan=True), name


def test_a_netcdf4_dimension_without_a_variable_is_not_presented():
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_netcdf4.h5")
    assert own(root)["unpresented"]["x"] == "dimension_only"
    assert "x" not in root


@pytest.mark.parametrize(("name", "want"), [
    ("sst", ["time", "x"]),
    ("time", ["time"]),
    ("_nc4_non_coord_depth", ["time", "depth"]),
    ("label", ["x", "string4"]),
    ("inner/anomaly", ["time", "y"]),
    ("inner/y", ["y"]),
])
def test_dimension_names_come_from_the_scales(name, want):
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_netcdf4.h5")
    array = root[name]
    assert isinstance(array, zarr.Array)
    assert isinstance(array.metadata, ArrayV3Metadata)
    assert list(array.metadata.dimension_names or []) == want


# the accepted fixtures h5netcdf cannot open: a name or link h5py cannot resolve
H5NETCDF_REFUSES = {"hdf5_attributes.h5", "hdf5_external.h5", "hdf5_external_target.h5",
                    "hdf5_links_earliest.h5", "hdf5_links_latest.h5"}


def groups(root: zarr.Group) -> list[tuple[str, zarr.Group]]:
    """The hierarchy's groups but `refkv_source`, by path."""
    out, stack = [], [("", root)]
    while stack:
        path, g = stack.pop()
        out.append((path, g))
        stack.extend((f"{path}/{n}".lstrip("/"), c) for n, c in g.groups() if n != "refkv_source")
    return out


@pytest.mark.parametrize("path", [p for p in ACCEPTED if p.name not in H5NETCDF_REFUSES], ids=lambda p: p.name)
def test_dimension_names_are_h5netcdfs(path):
    """Every array has the dimension names h5netcdf gives its variable with phony_dims="sort",
    then a fixed-length string's trailing axis."""
    root, _ = opened(path)
    with h5netcdf.File(path, "r", phony_dims="sort") as f:
        stack = [f]
        while stack:
            g = stack.pop()
            stack.extend(g.groups.values())
            for v in g.variables.values():
                name = v.name.lstrip("/")
                if name in UNPRESENTED.get(path.name, {}) or name not in root:  # not presented, or a link
                    continue
                array = root[name]
                assert isinstance(array, zarr.Array)
                assert isinstance(array.metadata, ArrayV3Metadata)
                want = [*v.dimensions, *([f"string{v.dtype.itemsize}"] if v.dtype.kind == "S" else [])]
                assert list(array.metadata.dimension_names or []) == want, name


def test_a_linked_dataset_is_numbered_in_the_linking_group(monkeypatch):
    """What an external link reaches counts among the linking group's members, as h5netcdf counts
    it (which refuses this file for its dangling links), presented or not: the root's lengths 4
    (absent_file), 5, 3, 1 (linked_references) and 12, then the linked group's 6, 4, 1 (references)
    and 2."""
    path = paths.of("hdf5").fixtures / "hdf5_external.h5"
    monkeypatch.chdir(path.parent)
    root, _ = opened(path)
    want = {
        "linked_dataset": ["phony_dim_1", "phony_dim_2"], "own": ["phony_dim_2"],
        "spread": ["phony_dim_4", "phony_dim_0"], "linked_group/chunked": ["phony_dim_5", "phony_dim_6"],
        "linked_group/strings": ["phony_dim_8"],
    }
    for name, names in want.items():
        array = root[name]
        assert isinstance(array.metadata, ArrayV3Metadata)
        assert list(array.metadata.dimension_names or []) == names, name


def test_unscaled_datasets_share_names_by_length_within_a_group():
    root, _ = opened(paths.of("hdf5").fixtures / "hdf5_phony_dims.h5")
    want = {
        "a": ["phony_dim_0", "phony_dim_1"], "b": ["phony_dim_1", "phony_dim_2"], "c": ["phony_dim_3"],
        "text": ["phony_dim_0", "string4"], "z": ["phony_dim_4"], "g/d": ["phony_dim_5", "phony_dim_6"],
        "g/e": ["phony_dim_6"], "g/h/f": ["phony_dim_7", "phony_dim_8"], "scaled/x": ["x"],
        "scaled/u": ["x", "phony_dim_10"], "scaled/w": ["x"],
    }
    for name, names in want.items():
        array = root[name]
        assert isinstance(array.metadata, ArrayV3Metadata)
        assert list(array.metadata.dimension_names or []) == names, name
    assert isinstance(root["scalar"].metadata, ArrayV3Metadata)
    assert root["scalar"].metadata.dimension_names is None


@pytest.mark.parametrize("path", ACCEPTED, ids=lambda p: p.name)
def test_every_array_is_a_variable_of_xarray_and_virtualizarr(path, monkeypatch):
    """Each group opens as an xarray dataset whose variables are its arrays, by their dimension
    names, and as a VirtualiZarr virtual dataset, whose variables need dimension names."""
    monkeypatch.chdir(path.parent)
    store = refkv.zarr.store(zarrify(str(path)))
    for name, group in groups(zarr.open_group(store, mode="r")):
        arrays = dict(group.arrays())
        ds = xr.open_zarr(store, group=name or None, consolidated=False, zarr_format=3, decode_cf=False)
        assert set(ds.variables) == set(arrays), name
        manifests = {}
        for k, array in arrays.items():
            assert isinstance(array.metadata, ArrayV3Metadata)
            assert ds[k].dims == tuple(array.metadata.dimension_names or ()), f"{name}/{k}"
            empty = ChunkManifest(entries={}, shape=array.cdata_shape)
            manifests[k] = ManifestArray(metadata=array.metadata, chunkmanifest=empty)
        assert set(ManifestGroup(arrays=manifests, attributes={}).to_virtual_dataset().variables) == set(arrays), name


def test_strings_past_the_default_refuse_and_raised_read_in_full(tmp_path):
    """A dataset of more strings than `hdf5.max_strings`'s default is `BudgetExceeded` naming it, not
    a dataset recorded unread, and with the limit raised it is read and presented."""
    path = tmp_path / "s.h5"
    with h5py.File(path, "w") as f:
        # one chunk never written: the strings count by the shape, before any is read
        f.create_dataset("s", shape=(2**20 + 1,), dtype=h5py.string_dtype(), chunks=(2**20 + 1,))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(path))
    assert e.value.limit == "hdf5.max_strings"
    assert "s/zarr.json" in dict(zarrify(str(path), limits={"hdf5.max_strings": 2**21}).mapping)


def test_a_linked_file_past_a_default_refuses_and_raised_is_followed(tmp_path):
    """A file an external link names whose strings are past `hdf5.max_strings`'s default is
    `BudgetExceeded` naming it, not a link left unfollowed, and raised, the link is followed."""
    with h5py.File(tmp_path / "b.h5", "w") as f:
        f.create_dataset("s", shape=(2**20 + 1,), dtype=h5py.string_dtype(), chunks=(2**20 + 1,))
    with h5py.File(tmp_path / "a.h5", "w") as f:
        f["b"] = h5py.ExternalLink("b.h5", "/")
    a, scope = str(tmp_path / "a.h5"), str(tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        zarrify(a, scope=scope)
    assert e.value.limit == "hdf5.max_strings"
    raised = dict(zarrify(a, scope=scope, limits={"hdf5.max_strings": 2**21}).mapping)
    assert "b/zarr.json" in raised
    assert "b/s/zarr.json" in raised
