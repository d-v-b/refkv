import hashlib
import itertools
from typing import Literal

import pytest
import xarray as xr
from helpers import zarrify

import refkv.zarr
from refkv.errors import ResolutionError
from refkv.pb import Concat
from refkv.shards import write_vzip_sharded
from refkv.vzip.archive import VZipWriter
from refkv.vzip.store import VZipStore


def test_virtual_shards_roundtrip(netcdf_files, tmp_path):
    paths, expected = netcdf_files
    vds = xr.concat([zarrify(p) for p in paths], dim="time", coords="minimal",
                    compat="override", data_vars="all")
    locations: list[Literal["end", "start"]] = ["end", "start"]
    cases = itertools.product([False, True], [None, 128], locations)
    for inline, page_size, loc in cases:
        out = tmp_path / f"s{inline}{page_size}{loc}.vzip"
        # temp: one shard per file (4 time steps x the full 2x2 spatial chunk grid)
        write_vzip_sharded(vds, out, {"temp": (4, 2, 2), "mask": (4, 3, 4)},
                           inline_index=inline, page_size=page_size, index_location=loc)
        zs = refkv.zarr.open(out, policy=refkv.Policy(prefixes=(tmp_path.as_uri() + "/",)))
        ds = xr.open_zarr(zs, consolidated=True, zarr_format=3)
        xr.testing.assert_identical(ds.load(), expected.load())
        s = zs.reader
        assert isinstance(s, VZipStore)
        refs = [k for k in s.list() if s.classify(k) == "reference"]
        e = s.entry("temp/c/0/0/0")
        assert e is not None
        assert isinstance(e.ref, Concat)
        assert e.ref.parts[0 if loc == "start" else 1].size == 16 * 16
        assert sorted(refs) == [f"{v}/c/{i}/0/0" for v in ("mask", "temp") for i in range(3)]


# The sha-256 of each archive `write_vzip_sharded` writes of the netCDF files' virtual dataset, its
# sources named by https URLs, by (inline_index, page_size, index_location): the archives are
# pinned byte for byte.
DIGESTS: dict[tuple[bool, int | None, Literal["end", "start"]], str] = {
    (False, None, "end"): "adeaec1d292c5ece0e88185f428e28b33eff7acd14bb0b9938620d4647a55450",
    (False, None, "start"): "04592a383f65b4bb1ba7236091731c88ae77a8a71c6be88a6f17fa2ab2c9ecfe",
    (False, 128, "end"): "8f1c48b4a3ef1d6634873800a52baee93b42eb6d815753f2281b1835065e6f2b",
    (False, 128, "start"): "9dc7bc8c9beeb0af082e8f767a017b0ec1b5040a61a5ce2c952a3dfc238b41ea",
    (True, None, "end"): "1e407d04a91e984749a48abcfc5ad7e421341148d08a948689bb849fff74d7f6",
    (True, None, "start"): "16b22cfef3badbab113587f6b142c6a030ee8c249a27e0fe7207f9499fab9155",
    (True, 128, "end"): "f74fb1e772d8368f842beacc5f26050319840f2ebd2829371b4b690f56db76f8",
    (True, 128, "start"): "15473414ba26ec44ae84dfb4ff2d91f030d7e0f03274fef14f8d63762c4fb514",
}


def test_virtual_shards_archives_are_pinned(netcdf_files, tmp_path):
    """The archives are the same, byte for byte, wherever the files are: their URLs are made the
    same, `https://data.example/nc/<name>`."""
    paths, _ = netcdf_files
    vds = xr.concat([zarrify(p) for p in paths], dim="time", coords="minimal",
                    compat="override", data_vars="all")
    prefix = tmp_path.as_uri() + "/"
    vds = vds.vz.rename_paths(lambda url: "https://data.example/nc/" + url.removeprefix(prefix))
    written = {}
    for inline, page_size, loc in DIGESTS:
        out = tmp_path / f"s{inline}{page_size}{loc}.vzip"
        write_vzip_sharded(vds, out, {"temp": (4, 2, 2), "mask": (4, 3, 4)},
                           inline_index=inline, page_size=page_size, index_location=loc)
        written[inline, page_size, loc] = hashlib.sha256(out.read_bytes()).hexdigest()
    assert written == DIGESTS


def test_shard_spanning_files_rejected(netcdf_files, tmp_path):
    paths, _ = netcdf_files
    vds = xr.concat([zarrify(p) for p in paths], dim="time", coords="minimal",
                    compat="override", data_vars="all")
    with pytest.raises(ValueError, match="spans 2 files"):
        write_vzip_sharded(vds, tmp_path / "x.vzip", {"temp": (8, 2, 2), "mask": (4, 3, 4)})


def s3_dataset(paths, tmp_path):
    """The netCDF files' virtual dataset, its sources named by `s3://` URLs."""
    vds = xr.concat([zarrify(p) for p in paths], dim="time", coords="minimal",
                    compat="override", data_vars="all")
    prefix = tmp_path.as_uri() + "/"
    return vds.vz.rename_paths(lambda url: "s3://bucket/" + url.removeprefix(prefix))


def test_the_reader_policy_given_decides_the_sources(netcdf_files, tmp_path):
    """The sources are checked against `policy`, as `ReferenceStore.save_vzip` checks them."""
    paths, _ = netcdf_files
    out = tmp_path / "s3.vzip"
    write_vzip_sharded(s3_dataset(paths, tmp_path), out, {"temp": (4, 2, 2), "mask": (4, 3, 4)},
                       policy=refkv.Policy(schemes=frozenset({"s3"})))
    s = refkv.ReferenceStore.from_store(VZipStore(str(out)))
    assert {src.url for src in s.sources if src.url is not None} == {f"s3://bucket/f{i}.nc" for i in range(3)}


def test_a_source_the_default_policy_refuses_is_not_written(netcdf_files, tmp_path):
    paths, _ = netcdf_files
    out = tmp_path / "s3.vzip"
    with pytest.raises(ResolutionError, match="the default reader policy refuses 3 of its"):
        write_vzip_sharded(s3_dataset(paths, tmp_path), out, {"temp": (4, 2, 2), "mask": (4, 3, 4)})
    assert not out.exists()


def test_a_failed_write_keeps_the_previous_file(netcdf_files, tmp_path, monkeypatch):
    def refuse(_self):
        raise ValueError("refused")

    paths, _ = netcdf_files
    vds = xr.concat([zarrify(p) for p in paths], dim="time", coords="minimal",
                    compat="override", data_vars="all")
    out = tmp_path / "written"
    out.mkdir()
    path = out / "x.vzip"
    path.write_bytes(b"previous")
    monkeypatch.setattr(VZipWriter, "close", refuse)
    with pytest.raises(ValueError, match="refused"):
        write_vzip_sharded(vds, path, {"temp": (4, 2, 2), "mask": (4, 3, 4)})
    assert path.read_bytes() == b"previous"
    assert [p.name for p in out.iterdir()] == ["x.vzip"]
