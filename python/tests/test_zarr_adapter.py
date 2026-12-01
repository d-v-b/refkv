"""`refkv.zarr`: a reference store read through zarr's store interface gives what the refkv
store gives (the mutations it rejects are in test_refstore.py)."""

import subprocess
import sys

import pytest
from test_store_operations import VALUES, _stores
from zarr.abc.store import OffsetByteRequest, RangeByteRequest, SuffixByteRequest
from zarr.core.buffer import default_buffer_prototype
from zarr.core.sync import sync

import refkv
import refkv.zarr
from refkv import OffsetRequest, RangeRequest, SuffixRequest

PROTO = default_buffer_prototype()


def test_zarr_reads_what_the_store_reads(tmp_path):
    """get (each byte request), get_partial_values, exists, list, list_prefix and
    list_dir, through zarr, for each store and for `refkv.zarr.open`."""
    requests = {None: None, RangeByteRequest(1, 3): RangeRequest(1, 3),
                OffsetByteRequest(2): OffsetRequest(2), SuffixByteRequest(2): SuffixRequest(2)}
    stores = {name: refkv.zarr.store(s) for name, s in _stores(tmp_path).items()}
    policy = refkv.Policy(prefixes=(tmp_path.as_uri() + "/",))
    stores["refkv.zarr.open"] = refkv.zarr.open(tmp_path / "None.vzip", policy=policy)

    async def read(zs):
        got = {}
        for key in [*VALUES, "nope", "__vz__/shared"]:
            for zr, r in requests.items():
                b = await zs.get(key, PROTO, zr)
                got[key, r] = None if b is None else b.to_bytes()
        partial = await zs.get_partial_values(PROTO, [("a", RangeByteRequest(0, 2)), ("nope", None)])
        return (got, [None if b is None else b.to_bytes() for b in partial],
                {k: await zs.exists(k) for k in ["a", "b", "nope", "__vz__/shared"]},
                [k async for k in zs.list()], [k async for k in zs.list_prefix("d/")],
                [k async for k in zs.list_dir("d")])

    for name, zs in stores.items():
        assert zs.read_only, name
        assert not zs.supports_writes, name
        assert zs.supports_listing, name
        s = zs.reader
        want = {(k, r): s.get(k, r) for k in [*VALUES, "nope", "__vz__/shared"]
                for r in requests.values()}
        assert sync(read(zs)) == (
            want, [b"pl", None], {"a": True, "b": True, "nope": False, "__vz__/shared": False},
            ["a", "b", "c", "d/e", "d/f/g"], ["d/e", "d/f/g"], ["e", "f"]), name


def test_getsize_says_a_value_s_size_without_reading_a_source(tmp_path):
    """A reference's size comes from its ranges, which zarr-http-server asks for each suffix range: a
    shard's index must not cost the shard."""
    for name, s in _stores(tmp_path).items():
        s.stats.reset()
        zs = refkv.zarr.store(s)
        assert {k: sync(zs.getsize(k)) for k in VALUES} == {k: len(v) for k, v in VALUES.items()}, name
        assert s.stats.external_requests == 0, name


def test_getsize_of_a_rewritten_document_is_its_rewritten_size(tmp_path):
    """A `zarr.json` is rewritten when read (by the formats' `zarr_document` hooks), so its size is not its entry's."""
    (tmp_path / "src.bin").write_bytes(b"")
    doc = b'{"zarr_format": 3, "node_type": "group", "attributes": {"a": 1}}'
    zs = refkv.zarr.store(refkv.ReferenceStore({"zarr.json": doc}, []))
    got = sync(zs.get("zarr.json", PROTO))
    assert got is not None
    assert sync(zs.getsize("zarr.json")) == len(got.to_bytes())


def test_getsize_of_a_missing_key_raises(tmp_path):
    for name, s in _stores(tmp_path).items():
        with pytest.raises(FileNotFoundError):
            sync(refkv.zarr.store(s).getsize("nope"))
        assert s.stats.external_requests == 0, name


def test_store_refuses_another_type():
    with pytest.raises(TypeError, match="wraps a reference store"):
        refkv.zarr.store({"a": b""})  # pyrefly: ignore[bad-argument-type] (the type refused)


def test_without_zarr_the_adapter_names_its_extra():
    code = ("import sys; sys.modules['zarr'] = None\n"
            "import refkv\n"
            "try:\n"
            "    refkv.zarr\n"
            "except ImportError as e:\n"
            "    print(e)\n")
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True)
    assert "refkv.zarr needs 'zarr', which refkv's 'zarr' extra installs" in out.stdout
    assert "refkv[zarr]" in out.stdout
