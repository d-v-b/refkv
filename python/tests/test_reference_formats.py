"""Reference stores to and from other reference formats: kerchunk's JSON (`refkv.kerchunk`), and
Icechunk and kerchunk's Parquet (`refkv.zarr.interop`). Each translates references to references,
and refuses, listing them, the values its target cannot hold."""

import json

import numpy as np
import paths
import pytest
import zarr
import zarr.storage

import refkv.zarr
from refkv import Concat, Policy, Range, ReferenceStore, Source
from refkv.errors import BudgetExceeded, ResolutionError
from refkv.kerchunk import from_kerchunk_json, kerchunk_url, parse_kerchunk_json, to_kerchunk_json
from refkv.policy import crc32c
from refkv.translate import UntranslatableError
from refkv.zarr.interop import from_icechunk, from_kerchunk_parquet, to_icechunk, to_kerchunk_parquet
from refkv.zarrify import zarrify


@pytest.fixture
def blob(tmp_path):
    """A file of ten known bytes, named with a space (which a URL encodes), its URL, and a policy
    that lets a store read it."""
    path = tmp_path / "my blob.bin"
    path.write_bytes(b"0123456789")
    return path.as_uri(), Policy(prefixes=(f"{tmp_path.as_uri()}/",))


def resolved(store):
    """Each key the store presents, and its bytes."""
    return {k: store.get(k) for k in store.mapping if not k.startswith("__vz__/")}


def same(a, b):
    """Two stores' presented bytes are the same, metadata documents compared as JSON."""
    a, b = resolved(a), resolved(b)
    assert set(a) == set(b)
    for k in a:
        doc = k.rsplit("/", 1)[-1] in ("zarr.json", ".zarray", ".zattrs", ".zgroup")
        assert (json.loads(a[k]) == json.loads(b[k])) if doc else a[k] == b[k], k


def every_kind(url, policy, **source):
    """A store with a value of each kind an export flattens."""
    mapping = {
        "zarr.json": b'{"zarr_format": 3}',
        "shared": b"KEYBYTES",
        "__vz__/hidden": b"HIDDEN",
        "literal": Range(data=b"\x00\xffbinary"),
        "range": Range(source=0, offset=2, length=5),
        "data": Range(source=1, offset=1, length=2),
        "checked": Range(source=1, offset=0, length=3, crc32c=crc32c(b"xyz")),
        "through_key": Range(source=2, offset=1, length=2),
        "through_hidden": Range(source=3, offset=0, length=3),
        "one_part": Concat((Range(source=0, offset=0, length=2),)),
        "adjacent": Concat((Range(source=0, offset=0, length=2), Range(source=0, offset=2, length=3))),
        "held": Concat((Range(data=b"ab"), Range(source=1, offset=0, length=1))),
    }
    sources = [Source(url=url, **source), Source(data=b"xyz"), Source(key="shared"), Source(key="__vz__/hidden")]
    return ReferenceStore(mapping, sources, policy=policy)


def test_kerchunk_json_round_trips_every_kind_of_value(blob, tmp_path):
    url, policy = blob
    name = "file://" + str(tmp_path / "my blob.bin")  # decoded, as fsspec reads a file: path
    store = every_kind(url, policy)
    refs = to_kerchunk_json(store, tmp_path / "refs.json")
    assert refs["refs"]["range"] == [name, 2, 5]
    assert refs["refs"]["adjacent"] == [name, 0, 5]
    assert refs["refs"]["literal"].startswith("base64:")
    assert (refs["refs"]["data"], refs["refs"]["checked"]) == ("yz", "xyz")
    assert (refs["refs"]["through_key"], refs["refs"]["through_hidden"]) == ("EY", "HID")
    assert "__vz__/hidden" not in refs["refs"]
    for given in (refs, (tmp_path / "refs.json").read_text()):
        same(from_kerchunk_json(given, policy=policy), store)
    # what kerchunk's own reader, fsspec, reads of them
    fsspec = pytest.importorskip("fsspec")
    reference = fsspec.filesystem("reference", fo=refs)
    assert {k: reference.cat(k) for k in refs["refs"]} == resolved(store)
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


def test_kerchunk_json_refuses_a_range_whose_crc32c_its_bytes_lack():
    store = ReferenceStore({"a": Range(source=0, offset=0, length=3, crc32c=0xBAD)}, [Source(data=b"xyz")])
    with pytest.raises(UntranslatableError, match="CRC-32C"):
        to_kerchunk_json(store)


def test_kerchunk_json_refuses_a_range_past_its_sources_end():
    store = ReferenceStore({"a": Range(source=0, offset=1, length=10)}, [Source(data=b"xyz")])
    with pytest.raises(UntranslatableError, match="of a source of 3 bytes"):
        to_kerchunk_json(store)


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


def test_a_kerchunk_template_expression_is_refused():
    with pytest.raises(ValueError, match="template expressions"):
        parse_kerchunk_json({"version": 1, "templates": {"u": "x"}, "refs": {"a": ["{{u|upper}}/x", 0, 1]}})


def test_a_kerchunk_reference_into_fsspecs_target_is_refused():
    with pytest.raises(ValueError, match="a kerchunk reference is"):
        parse_kerchunk_json({"a": [None, 100, 20]})


def test_a_kerchunk_reference_of_a_negative_offset_is_refused():
    with pytest.raises(ValueError, match="whole numbers"):
        parse_kerchunk_json({"a": ["s3://b/k", -1, 20]})


def test_a_kerchunk_name_becomes_a_refkv_url():
    parsed = parse_kerchunk_json({"a": ["/data/my file 100%.nc", 0, 1], "b": ["s3://b/x y", 0, 1],
                                  "c": ["https://h/x%20y", 0, 1]})
    assert parsed.values == {"a": ("/data/my%20file%20100%25.nc", 0, 1), "b": ("s3://b/x%20y", 0, 1),
                             "c": ("https://h/x%20y", 0, 1)}


def test_a_whole_object_reference_is_sized_only_by_resolve(blob):
    url, policy = blob
    name = kerchunk_url(url)  # kerchunk names a file: object by its decoded path
    parsed = parse_kerchunk_json({"version": 1, "templates": {"u": name}, "refs": {"a": ["{{u}}"], "b": [name, 1, 2]}})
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


def test_resolve_refuses_a_url_its_policy_refuses(blob):
    url, _policy = blob
    with pytest.raises(ResolutionError):
        parse_kerchunk_json({"a": [url]}).resolve()  # Policy() reads no file: URL


# ----------------------------------------------------------------------------- Icechunk


def icechunk_repo(prefix=None, directory=None):
    icechunk = pytest.importorskip("icechunk")
    if prefix is None:
        return icechunk.Repository.create(icechunk.in_memory_storage())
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
    kept = ReferenceStore({k: v for k, v in store.mapping.items() if not k.startswith("refkv_source/")},
                          store.sources, url=store.url, policy=Policy(prefixes=(prefix,)))
    same(back, kept)


def test_icechunk_round_trips_held_chunks_and_a_0d_array():
    memory = zarr.storage.MemoryStore()
    group = zarr.open_group(memory, mode="w")
    group.create_array("scalar", shape=(), dtype="i4")[...] = 7  # an inline chunk, key "scalar/c"
    big = group.create_array("big", shape=(2000,), chunks=(1000,), dtype="u1", compressors=None)
    big[:] = np.arange(2000) % 251  # native chunks, past Icechunk's inline threshold
    store = ReferenceStore({k: v.to_bytes() for k, v in memory._store_dict.items()})
    assert "scalar/c" in store.mapping
    repo = icechunk_repo()
    session = repo.writable_session("main")
    to_icechunk(store, session)
    session.commit("refkv")
    same(from_icechunk(repo.readonly_session("main")), store)


def test_icechunk_refuses_two_checksums_not_dropped(blob):
    url, policy = blob
    store = ReferenceStore({"a": Range(source=0, offset=0, length=1)},
                           [Source(url=url, etag='"abc"', modified_not_after=1)], policy=policy)
    with pytest.raises(UntranslatableError, match="keeps one"):
        to_icechunk(store, object())


# ---------------------------------------------------------------------- kerchunk Parquet

V2 = {
    ".zgroup": json.dumps({"zarr_format": 2}),
    "a/.zarray": json.dumps({"shape": [6], "chunks": [2], "dtype": "|u1", "compressor": None, "fill_value": 0,
                             "order": "C", "filters": None, "zarr_format": 2}),
    "a/.zattrs": "{}",
}


def test_kerchunk_parquet_round_trips_a_zarr_v2_hierarchy(blob, tmp_path):
    pytest.importorskip("kerchunk")
    url, policy = blob
    # a reference of no bytes at offset 0, which Parquet would read back as the whole object
    name = kerchunk_url(url)
    store = from_kerchunk_json({**V2, "a/0": [name, 0, 2], "a/1": [name, 4, 2], "a/2": [name, 0, 0]}, policy=policy)
    to_kerchunk_parquet(store, tmp_path / "refs.parq")
    same(from_kerchunk_parquet(tmp_path / "refs.parq").store(policy=policy), store)


def test_kerchunk_parquet_refuses_a_directory_that_exists(blob, tmp_path):
    pytest.importorskip("kerchunk")
    _url, policy = blob
    (tmp_path / "refs.parq").mkdir()
    with pytest.raises(FileExistsError):
        to_kerchunk_parquet(from_kerchunk_json(V2, policy=policy), tmp_path / "refs.parq")


def test_kerchunk_parquet_refuses_a_chunk_outside_its_arrays_grid(blob, tmp_path):
    pytest.importorskip("kerchunk")
    url, policy = blob
    with pytest.raises(UntranslatableError, match="outside the array's grid") as e:
        to_kerchunk_parquet(from_kerchunk_json({**V2, "a/3": [url, 0, 1]}, policy=policy), tmp_path / "refs.parq")
    assert set(e.value.problems) == {"a/3"}
    assert not (tmp_path / "refs.parq").exists()


def test_kerchunk_parquet_refuses_a_key_of_no_array(blob, tmp_path):
    pytest.importorskip("kerchunk")
    url, policy = blob
    with pytest.raises(UntranslatableError, match="no array's chunks"):
        to_kerchunk_parquet(from_kerchunk_json({**V2, "b/0": [url, 0, 1]}, policy=policy), tmp_path / "refs.parq")


def test_kerchunk_parquet_refuses_a_key_named_as_its_index(blob, tmp_path):
    pytest.importorskip("kerchunk")
    _url, policy = blob
    with pytest.raises(UntranslatableError, match="own index"):
        to_kerchunk_parquet(from_kerchunk_json({**V2, ".zmetadata": "{}"}, policy=policy), tmp_path / "refs.parq")
