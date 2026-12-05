"""Reference stores to and from other reference formats: kerchunk's JSON (`refkv.kerchunk`), and
Icechunk and kerchunk's Parquet (`refkv.zarr.interop`). Each translates references to references,
and refuses, listing them, the values its target cannot hold."""

import json

import numpy as np
import paths
import pytest
import zarr

import refkv.zarr
from refkv import Concat, Policy, Range, ReferenceStore, Source
from refkv.errors import BudgetExceeded
from refkv.kerchunk import from_kerchunk_json, parse_kerchunk_json, to_kerchunk_json
from refkv.translate import UntranslatableError
from refkv.zarr.interop import from_icechunk, from_kerchunk_parquet, to_icechunk, to_kerchunk_parquet
from refkv.zarrify import zarrify


@pytest.fixture
def blob(tmp_path):
    """A file of ten known bytes, its URL, and a policy that lets a store read it."""
    path = tmp_path / "blob.bin"
    path.write_bytes(b"0123456789")
    return path.as_uri(), Policy(prefixes=(f"{tmp_path.as_uri()}/",))


def resolved(store):
    return {k: store.get(k) for k in store.mapping}


def every_kind(url, policy, **source):
    """A store with a value of each kind an export flattens."""
    mapping = {
        "zarr.json": b'{"zarr_format": 3}',
        "shared": b"KEYBYTES",
        "literal": Range(data=b"\x00\xffbinary"),
        "range": Range(source=0, offset=2, length=5),
        "data": Range(source=1, offset=1, length=2),
        "through_key": Range(source=2, offset=1, length=2),
        "one_part": Concat((Range(source=0, offset=0, length=2),)),
        "adjacent": Concat((Range(source=0, offset=0, length=2), Range(source=0, offset=2, length=3))),
        "held": Concat((Range(data=b"ab"), Range(source=1, offset=0, length=1))),
    }
    sources = [Source(url=url, **source), Source(data=b"xyz"), Source(key="shared")]
    return ReferenceStore(mapping, sources, policy=policy)


def test_kerchunk_json_round_trips_every_kind_of_value(blob, tmp_path):
    url, policy = blob
    store = every_kind(url, policy)
    refs = to_kerchunk_json(store, tmp_path / "refs.json")
    assert refs["refs"]["range"] == [url, 2, 5]
    assert refs["refs"]["through_key"] == "EY"
    assert refs["refs"]["adjacent"] == [url, 0, 5]
    assert refs["refs"]["literal"].startswith("base64:")
    assert refs["refs"]["data"] == "yz"
    for given in (refs, (tmp_path / "refs.json").read_text()):
        back = from_kerchunk_json(given, policy=policy)
        assert resolved(back) == resolved(store)
    # pins dropped by name
    pinned = every_kind(url, policy, etag='"abc"', size=10)
    assert to_kerchunk_json(pinned, drop={"etag", "size"}) == refs


def test_kerchunk_json_refuses_a_concatenation_of_two_places(blob):
    url, policy = blob
    store = ReferenceStore({"a": Concat((Range(source=0, offset=0, length=1), Range(source=0, offset=5, length=1)))},
                           [Source(url=url)], policy=policy)
    with pytest.raises(UntranslatableError) as e:
        to_kerchunk_json(store)
    assert set(e.value.problems) == {"a"}


def test_kerchunk_json_refuses_a_pin_not_dropped(blob):
    url, policy = blob
    with pytest.raises(UntranslatableError, match="etag"):
        to_kerchunk_json(every_kind(url, policy, etag='"abc"'))


def test_kerchunk_json_refuses_to_refer_to_bytes_the_store_holds(blob):
    url, policy = blob
    with pytest.raises(UntranslatableError) as e:
        to_kerchunk_json(every_kind(url, policy), copy_below=4)
    assert {"zarr.json", "literal"} <= set(e.value.problems)


def test_drop_refuses_a_name_of_no_pin(blob):
    url, policy = blob
    with pytest.raises(ValueError, match="drop takes"):
        to_kerchunk_json(every_kind(url, policy), drop={"md5"})


def test_kerchunk_gen_entries_are_refused():
    with pytest.raises(ValueError, match="gen"):
        parse_kerchunk_json({"version": 1, "refs": {}, "gen": [{"key": "a/{{i}}"}]})


def test_a_kerchunk_template_of_no_definition_is_refused():
    with pytest.raises(ValueError, match="template"):
        parse_kerchunk_json({"version": 1, "templates": {}, "refs": {"a": ["{{u}}/x", 0, 1]}})


def test_a_whole_object_reference_is_sized_only_by_resolve(blob):
    url, policy = blob
    parsed = parse_kerchunk_json({"version": 1, "templates": {"u": url}, "refs": {"a": ["{{u}}"], "b": [url, 1, 2]}})
    assert parsed.unsized == (url,)
    with pytest.raises(ValueError, match="no size"):
        parsed.store()
    store = parsed.resolve(policy=policy)
    assert resolved(store) == {"a": b"0123456789", "b": b"12"}
    assert store.sources[0].size is None
    pinned = parsed.resolve(policy=policy, pin=True)
    assert [s.size for s in pinned.sources] == [10]
    assert resolved(pinned) == resolved(store)


def test_resolve_refuses_more_requests_than_its_budget(blob):
    url, policy = blob
    parsed = parse_kerchunk_json({"a": [url], "b": [url + "x"]})
    with pytest.raises(BudgetExceeded) as e:
        parsed.resolve(policy=policy, max_requests=1)
    assert e.value.limit == "max_requests"


# ----------------------------------------------------------------------------- Icechunk


def icechunk_repo(prefix, directory):
    icechunk = pytest.importorskip("icechunk")
    config = icechunk.RepositoryConfig.default()
    container = icechunk.VirtualChunkContainer(prefix, icechunk.local_filesystem_store(directory))
    config.set_virtual_chunk_container(container)
    access = {prefix: icechunk.credentials.LocalFileSystemAccess}
    return icechunk.Repository.create(icechunk.in_memory_storage(), config, authorize_virtual_chunk_access=access)


def test_icechunk_round_trips_a_zarrified_file():
    fixture = paths.fixture("npy/npy_c_float64.npy")
    prefix = fixture.parent.as_uri() + "/"
    store = zarrify(str(fixture), policy=Policy(prefixes=(prefix,)))
    repo = icechunk_repo(prefix, str(fixture.parent))
    session = repo.writable_session("main")
    with pytest.raises(UntranslatableError, match="size"):  # zarrify pins each source's size
        to_icechunk(store, session, exclude=("refkv_source/",))
    to_icechunk(store, session, drop={"size"}, exclude=("refkv_source/",))
    session.commit("refkv")
    read = repo.readonly_session("main")
    want = zarr.open_group(refkv.zarr.store(store), mode="r")
    for name, array in want.arrays():
        got = zarr.open_array(read.store, path=name, mode="r")
        np.testing.assert_array_equal(got[...], array[...])
    back = from_icechunk(read, policy=Policy(prefixes=(prefix,)))
    kept = {k for k in store.mapping if not k.startswith("refkv_source/")}
    assert set(back.mapping) == kept
    for k in kept:
        a, b = store.get(k), back.get(k)
        assert a is not None, k
        assert b is not None, k
        assert (json.loads(a) == json.loads(b)) if k.endswith("zarr.json") else a == b, k


def test_icechunk_refuses_two_checksums_not_dropped(blob):
    url, policy = blob
    store = ReferenceStore({"a": Range(source=0, offset=0, length=1)},
                           [Source(url=url, etag='"abc"', modified_not_after=1)], policy=policy)
    with pytest.raises(UntranslatableError, match="keeps one"):
        to_icechunk(store, object())


# ---------------------------------------------------------------------- kerchunk Parquet

V2 = {
    ".zgroup": json.dumps({"zarr_format": 2}),
    "a/.zarray": json.dumps({"shape": [4], "chunks": [2], "dtype": "|u1", "compressor": None, "fill_value": 0,
                             "order": "C", "filters": None, "zarr_format": 2}),
    "a/.zattrs": "{}",
}


def test_kerchunk_parquet_round_trips_a_zarr_v2_hierarchy(blob, tmp_path):
    pytest.importorskip("kerchunk")
    url, policy = blob
    store = from_kerchunk_json({**V2, "a/0": [url, 0, 2], "a/1": [url, 4, 2]}, policy=policy)
    to_kerchunk_parquet(store, tmp_path / "refs.parq")
    back = from_kerchunk_parquet(tmp_path / "refs.parq").store(policy=policy)
    assert resolved(back)["a/0"] == b"01"
    assert resolved(back)["a/1"] == b"45"
    assert {json.loads(resolved(back)[k]) == json.loads(V2[k]) for k in V2} == {True}


def test_kerchunk_parquet_refuses_a_directory_that_exists(blob, tmp_path):
    pytest.importorskip("kerchunk")
    _url, policy = blob
    (tmp_path / "refs.parq").mkdir()
    with pytest.raises(FileExistsError):
        to_kerchunk_parquet(from_kerchunk_json(V2, policy=policy), tmp_path / "refs.parq")
