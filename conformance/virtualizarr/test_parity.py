"""refkv's VirtualiZarr parser against VirtualiZarr's own, on generated fixtures.

The goal of https://github.com/d-v-b/refkv/issues/271 is full feature parity: refkv replaces
every parser VirtualiZarr ships or documents, option for option. Each fixture is parsed twice: by
a VirtualiZarr parser, with the options of the case (each of VirtualiZarr's own parsers, and the
external ones its documentation names for TIFF and GRIB, virtual-tiff and gribberish), and by
refkv: by its drop-in parser of the same name and options, in `refkv.experimental_virtualizarr`, where it
has one, else by `refkv.experimental_virtualizarr.RefkvParser`, with its default
layout. The two ManifestStores are
compared aspect by aspect: which arrays they hold, at every level of the hierarchy, and for each
array both hold its shape, data type, fill value, dimension names, attributes, chunk byte ranges and
decoded values, and the root group's attributes. Each difference that
https://github.com/d-v-b/refkv/issues/271 tracks is a strict xfail in `KNOWN_GAPS`, its reason
naming the gap, so that the test fails once the gap closes and the entry has to go. `just
virtualizarr-parity` runs it, and CI's `virtualizarr-parity` job.
"""

from __future__ import annotations

import functools
import inspect
import json
import re
import shutil
import sys
import tomllib
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from importlib.metadata import requires
from pathlib import Path
from typing import Any

import h5py
import icechunk
import numpy as np
import pytest
import tifffile
import xarray as xr
import zarr
import zarr.storage
from astropy.io import fits
from gribberish.virtualizarr import GribberishParser
from kerchunk.df import refs_to_dataframe
from kerchunk.hdf import SingleHdf5ToZarr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore
from packaging.requirements import Requirement
from packaging.version import Version
from virtual_tiff import VirtualTIFF
from virtualizarr.manifests import ManifestGroup, ManifestStore
from virtualizarr.parsers import (
    DMRPPParser,
    ENVIParser,
    FITSParser,
    HDF4Parser,
    HDFParser,
    IcechunkParser,
    KerchunkJSONParser,
    KerchunkParquetParser,
    NetCDF3Parser,
    ZarrParser,
    ZippedZarrParser,
)

import refkv.experimental_virtualizarr
from refkv.errors import Rejected
from refkv.experimental_virtualizarr import RefkvParser

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import paths


@dataclass(frozen=True)
class Gap:
    """A gap of https://github.com/d-v-b/refkv/issues/271, by the heading of its item (or, for
    one the issue does not list yet, what differs), and the exception a comparison fails with
    while it is open."""

    reason: str
    raises: type[BaseException] = AssertionError


ASPECTS = ("arrays", "shape", "data type", "fill value", "dimension names", "attributes",
           "codecs", "byte ranges", "values", "root attributes", "groups")
"""What is compared. `arrays` is the arrays each store holds, `root attributes` the root
group's attributes, `groups` the groups below the root each holds and the attributes of each, and
the rest each array both stores hold; `codecs` is an array's chunk grid and codecs, `byte ranges`
the file, offset and length of each chunk."""

ENCODING_ONLY = frozenset({"level"})
"""Codec configuration that only an encoder reads, and that `codecs` leaves out."""


@dataclass(frozen=True)
class Case:
    """A fixture, the function that writes it into a directory and returns its path; the
    VirtualiZarr parser of its format, and the options it is given: `options`, and `located`, each
    made from the fixture's path. refkv's drop-in parser of the same name, where refkv has one, is
    given the same options; else `RefkvParser` is given `group`, and `ours`, its own options that
    are the case's where they are named otherwise."""

    write: Callable[[Path], Path]
    parser: Callable[..., Any]
    options: Mapping[str, Any] = field(default_factory=dict)
    located: Mapping[str, Callable[[Path], Any]] = field(default_factory=dict)
    group: str | None = None
    ours: Mapping[str, Any] = field(default_factory=dict)

    def theirs(self, path: Path, without: str | None = None) -> Any:
        """VirtualiZarr's parser, given the case's options, but `without`."""
        return self.parser(**{k: v for k, v in self.options.items() if k != without},
                           **{k: f(path) for k, f in self.located.items() if k != without})

    @property
    def drop_in(self) -> Callable[..., Any] | None:
        """refkv's drop-in parser of the case's parser: the class of its name in
        `refkv.experimental_virtualizarr`, None where there is none."""
        return getattr(refkv.experimental_virtualizarr, self.parser.__name__, None)

    def refkv(self, path: Path) -> Any:
        """refkv's parser: the drop-in, given the case's options, else `RefkvParser`."""
        if self.drop_in is not None:
            return self.drop_in(**self.options, **{k: f(path) for k, f in self.located.items()})
        return RefkvParser(group=self.group, **self.ours)

    @property
    def named(self) -> set[str]:
        """The options VirtualiZarr's parser is given."""
        return {*self.options, *self.located}

    @property
    def untranslated(self) -> list[str]:
        """The options VirtualiZarr's parser is given that refkv's is not, by its own name for
        them (`EQUIVALENTS`), with the same value: none for a drop-in, which is given them all."""
        if self.drop_in is not None:
            return []
        given = {"group": self.group, **self.ours}
        return sorted(n for n in self.named if n not in EQUIVALENTS
                      or n not in self.options or given.get(EQUIVALENTS[n]) != self.options[n])


EQUIVALENTS = {"group": "group", "skip_variables": "skip_variables", "drop_variables": "skip_variables"}
"""VirtualiZarr's parsers' options that RefkvParser takes, by RefkvParser's name for each."""


def dataset() -> xr.Dataset:
    return xr.Dataset(
        {"t": (("time", "lat", "lon"), np.arange(60, dtype="f4").reshape(3, 4, 5), {"units": "K"}),
         "p": (("lat", "lon"), np.arange(20.0).reshape(4, 5))},
        coords={"time": ("time", np.arange(3), {"units": "days since 2000-01-01"}),
                "lat": ("lat", np.arange(4.0)), "lon": ("lon", np.arange(5.0))},
        attrs={"title": "parity"},
    )


def netcdf4(d: Path) -> Path:
    p = d / "nc4.nc"
    dataset().to_netcdf(p, engine="h5netcdf", encoding={"t": {"chunksizes": (1, 2, 5), "zlib": True}})
    return p


def netcdf4_packed(d: Path) -> Path:
    p = d / "nc4_packed.nc"
    xr.Dataset({"s": (("x",), np.arange(6.0) * 0.5)}, coords={"x": np.arange(6)}).to_netcdf(
        p, engine="h5netcdf", encoding={"s": {"dtype": "i2", "scale_factor": 0.5, "_FillValue": -99}})
    return p


def netcdf4_strings(d: Path) -> Path:
    p = d / "nc4_str.nc"
    xr.Dataset({"name": (("x",), np.array(["ab", "cde"], dtype=object))}).to_netcdf(p, engine="h5netcdf")
    return p


def netcdf4_group(d: Path) -> Path:
    p = d / "nc4_groups.nc"
    dataset().to_netcdf(p, engine="h5netcdf", group="g")
    return p


def hdf5_plain(d: Path) -> Path:
    p = d / "plain.h5"
    with h5py.File(p, "w") as f:
        f.create_dataset("a", data=np.arange(16.0).reshape(4, 4), chunks=(2, 2))
    return p


def netcdf3(d: Path) -> Path:
    p = d / "nc3.nc"
    dataset()[["p"]].to_netcdf(p, engine="scipy", format="NETCDF3_64BIT")
    return p


def fits_image(d: Path) -> Path:
    p = d / "a.fits"
    fits.PrimaryHDU(np.arange(12, dtype="i4").reshape(3, 4)).writeto(p)
    return p


def zarr_v2(d: Path) -> Path:
    p = d / "v2.zarr"
    dataset().to_zarr(p, zarr_format=2, consolidated=False)
    return p


def zarr_v3(d: Path) -> Path:
    p = d / "v3.zarr"
    dataset().to_zarr(p, zarr_format=3, consolidated=False)
    return p


def zipped_zarr_v3(d: Path) -> Path:
    p = d / "z.zarr.zip"
    store = zarr.storage.ZipStore(p, mode="w")
    dataset().to_zarr(store, zarr_format=3, consolidated=False)
    store.close()
    return p


def envi(d: Path) -> Path:
    p = d / "e.img"
    p.write_bytes(np.arange(12, dtype="<i2").tobytes())
    (d / "e.hdr").write_text(
        "ENVI\nsamples = 4\nlines = 3\nbands = 1\nheader offset = 0\nfile type = ENVI Standard\n"
        "data type = 2\ninterleave = bsq\nbyte order = 0\n")
    return p


def hdf5_compound(d: Path) -> Path:
    p = d / "compound.h5"
    record = np.dtype([("a", "<i4"), ("b", "<f8")])
    with h5py.File(p, "w") as f:
        f.create_dataset("c", data=np.array([(1, 0.5), (2, 1.5), (3, 2.5)], dtype=record), chunks=(2,))
    return p


def hdf5_links(d: Path, references: bool = False) -> Path:
    """A dataset, and a hard link and a soft link to it in a group, and a relative soft link to a
    dataset of that group; a second hard link and a soft link to the group, and a soft link through
    the latter. With `references`, object references too, which HDFParser reads only with
    `links_and_references`."""
    p = d / "links.h5"
    with h5py.File(p, "w") as f:
        a = f.create_dataset("a", data=np.arange(4.0))
        g = f.create_group("g")
        g["hard"] = a
        g["soft"] = h5py.SoftLink("/a")
        g.create_dataset("b", data=np.arange(3, dtype="i2"), chunks=(2,))
        g.attrs["note"] = "the group"
        f["again"] = g
        f["elsewhere"] = h5py.SoftLink("g")
        g["relative"] = h5py.SoftLink("b")
        f.create_group("h")["through"] = h5py.SoftLink("/elsewhere/b")
        if references:
            f.attrs["ref"] = a.ref
            g.create_dataset("refs", data=np.array([a.ref, g.ref], dtype=h5py.ref_dtype))
    return p


def hdf5_external(d: Path) -> Path:
    """A dataset stored in a file beside the HDF5 file, which names it relative to itself."""
    p = d / "external.h5"
    (d / "external.bin").write_bytes(np.arange(6, dtype="<i4").tobytes())
    with h5py.File(p, "w") as f:
        f.create_dataset("e", shape=(6,), dtype="<i4", external=[("external.bin", 0, 24)])
    return p


def envi_bands(d: Path) -> Path:
    p = d / "b.img"
    p.write_bytes(np.arange(24, dtype="<i2").tobytes())
    (d / "b.hdr").write_text(
        "ENVI\nsamples = 4\nlines = 3\nbands = 2\nheader offset = 0\nfile type = ENVI Standard\n"
        "data type = 2\ninterleave = bsq\nbyte order = 0\n")
    return p


def envi_header_elsewhere(d: Path) -> Path:
    """An ENVI raster whose header is in another directory, under another name."""
    p = envi(d)
    (d / "headers").mkdir()
    (d / "e.hdr").rename(d / "headers" / "elsewhere.hdr")
    return p


def hdf4(d: Path) -> Path:
    """An HDF4 file of two scientific datasets, deflated, written as VirtualiZarr's own HDF4
    fixture is."""
    sd_module = pytest.importorskip("pyhdf.SD")  # not on every platform: pyproject.toml's marker
    SD, SDC = sd_module.SD, sd_module.SDC

    p = d / "sd.hdf"
    sd = SD(str(p), SDC.WRITE | SDC.CREATE | SDC.TRUNC)
    v = sd.create("line", SDC.INT16, (4,))
    v.setcompress(SDC.COMP_DEFLATE, 6)
    v[:] = np.array([11, 22, 33, 44], dtype=">i2")
    v.long_name = "a line"
    v.endaccess()
    w = sd.create("mask", SDC.UINT8, (6, 4))
    w.setcompress(SDC.COMP_DEFLATE, 6)
    w[:] = np.arange(24, dtype="u1").reshape(6, 4)
    w.endaccess()
    sd.end()
    return p


def copied(fixture: str) -> Callable[[Path], Path]:
    """A fixture of refkv's corpus, `<format>/<name>`, copied into the directory."""
    format_, name = fixture.split("/")

    def write(d: Path) -> Path:
        return Path(shutil.copy(paths.of(format_).fixtures / name, d / name))

    return write


def tiff(d: Path) -> Path:
    p = d / "t.tif"
    tifffile.imwrite(p, np.arange(64 * 48, dtype="<u2").reshape(64, 48), tile=(32, 16))
    return p


def references(d: Path, write: Callable[[Path], Path] = netcdf4) -> dict[str, Any]:
    """kerchunk's references to the netCDF4 fixture `write` writes beside them, no chunk inlined:
    each names the file, by its URL."""
    source = write(d)
    refs = SingleHdf5ToZarr(str(source), inline_threshold=0).translate()
    assert isinstance(refs, dict)
    named = json.dumps(refs)
    assert f'"{source}"' in named
    return json.loads(named.replace(f'"{source}"', f'"{source.as_uri()}"'))


def relative(d: Path) -> dict[str, Any]:
    """kerchunk's references with the file named relative to a root, `d` (the kerchunk parsers'
    `fs_root`)."""
    named = json.dumps(references(d))
    uri = f'"{(d / "nc4.nc").as_uri()}"'
    assert uri in named
    return json.loads(named.replace(uri, '"nc4.nc"'))


def kerchunk_json(d: Path, refs: Callable[[Path], dict[str, Any]] = references) -> Path:
    """The references as JSON, in a directory of their own below the file's: a reader that
    resolves a relative name beside the references does not find the file."""
    (d / "refs").mkdir()
    p = d / "refs" / "refs.json"
    p.write_text(json.dumps(refs(d)))
    return p


def kerchunk_parquet(d: Path, refs: Callable[[Path], dict[str, Any]] = references) -> Path:
    """The references as Parquet, in a directory of their own below the file's."""
    (d / "refs").mkdir()
    p = d / "refs" / "refs.parq"
    refs_to_dataframe(refs(d), str(p))
    return p


grouped_references = functools.partial(references, write=netcdf4_group)


def icechunk_repository(d: Path, group: str | None = None) -> Path:
    """An Icechunk repository of the netCDF4 fixture, written through VirtualiZarr from HDFParser's
    reading of it, at `group`: its data variables' chunks virtual, and its coordinates', which
    VirtualiZarr loads, native."""
    source = netcdf4(d)
    store = HDFParser()(source.as_uri(), ObjectStoreRegistry({"file://": LocalStore()}))
    prefix = d.as_uri() + "/"
    config = icechunk.RepositoryConfig.default()
    config.set_virtual_chunk_container(icechunk.VirtualChunkContainer(prefix, icechunk.local_filesystem_store(str(d))))
    p = d / "repo"
    access: dict[str, Any] = {prefix: icechunk.credentials.LocalFileSystemAccess}
    repo = icechunk.Repository.create(icechunk.local_filesystem_storage(str(p)), config,
                                      authorize_virtual_chunk_access=access)
    session = repo.writable_session("main")
    store.to_virtual_dataset().vz.to_icechunk(session.store, group=group)
    session.commit("parity")
    return p


def dmrpp(d: Path) -> Path:
    """A DMR++ document of an HDF5 file of two chunked datasets at its root and one in each of two
    groups, its chunks as HDF5 places them; each dataset's dimensions are its own, as a DAP4
    dimension's name is unique in its group."""
    source = d / "groups.h5"
    placed = (("", "r", (4, 4)), ("", "s", (2, 4)), ("g", "a", (4, 4)), ("h", "b", (2, 4)))
    with h5py.File(source, "w") as f:
        for group, name, shape in placed:
            f.require_group(group or "/").create_dataset(name, data=np.arange(float(np.prod(shape))).reshape(shape),
                                                         chunks=(2, 2))
    parts = []
    with h5py.File(source) as f:
        for group, name, (rows, columns) in placed:
            ds = f[f"{group}/{name}" if group else name].id
            chunks = [ds.get_chunk_info(i) for i in range(ds.get_num_chunks())]
            listed = "".join(f'<dmrpp:chunk offset="{c.byte_offset}" nBytes="{c.size}" '
                             f'chunkPositionInArray="[{c.chunk_offset[0]},{c.chunk_offset[1]}]"/>' for c in chunks)
            at = f"/{group}/" if group else "/"
            variable = (f'<Dimension name="{name}_y" size="{rows}"/><Dimension name="{name}_x" size="{columns}"/>'
                        f'<Float64 name="{name}"><Dim name="{at}{name}_y"/><Dim name="{at}{name}_x"/>'
                        '<dmrpp:chunks fillValue="0" byteOrder="LE">'
                        f'<dmrpp:chunkDimensionSizes>2 2</dmrpp:chunkDimensionSizes>{listed}</dmrpp:chunks></Float64>')
            parts.append(f'<Group name="{group}">{variable}</Group>' if group else variable)
    p = d / "groups.h5.dmrpp"
    p.write_text(
        '<?xml version="1.0" encoding="ISO-8859-1"?>\n'
        '<Dataset xmlns="http://xml.opendap.org/ns/DAP/4.0#" xmlns:dmrpp="http://xml.opendap.org/dap/dmrpp/1.0.0#" '
        f'dapVersion="4.0" dmrVersion="1.0" name="groups.h5" dmrpp:href="{source.as_uri()}" '
        f'dmrpp:version="3.21.1-451">{"".join(parts)}</Dataset>\n')
    return p


def hdf5_unnamed(d: Path) -> Path:
    """Two datasets of unnamed dimensions, the second in a group."""
    p = d / "unnamed.h5"
    with h5py.File(p, "w") as f:
        f.create_dataset("a", data=np.arange(4.0))
        f.create_group("g").create_dataset("b", data=np.arange(2.0))
    return p


def hdf5_names_twice(d: Path) -> Path:
    """A dataset at the root and another of its name in a group, and a second group."""
    p = d / "twice.h5"
    with h5py.File(p, "w") as f:
        f.create_dataset("p", data=np.arange(4.0))
        f.create_dataset("q", data=np.arange(3.0))
        f.create_group("g").create_dataset("p", data=np.arange(2.0))
        f.create_group("h").create_dataset("r", data=np.arange(5.0))
    return p


def fits_extensions(d: Path) -> Path:
    p = d / "ext.fits"
    fits.HDUList([fits.PrimaryHDU(np.arange(12, dtype="i4").reshape(3, 4)),
                  fits.ImageHDU(np.arange(6, dtype="f4").reshape(2, 3), name="SCI")]).writeto(p)
    return p


def zarr_v3_group(d: Path) -> Path:
    p = d / "grouped.zarr"
    dataset().to_zarr(p, group="g", zarr_format=3, consolidated=False)
    return p


def zipped_zarr_v3_group(d: Path) -> Path:
    p = d / "grouped.zarr.zip"
    store = zarr.storage.ZipStore(p, mode="w")
    dataset().to_zarr(store, group="g", zarr_format=3, consolidated=False)
    store.close()
    return p


def tiff_pages(d: Path) -> Path:
    """A TIFF file of two images of different shapes."""
    p = d / "pages.tif"
    with tifffile.TiffWriter(p) as w:
        w.write(np.arange(64 * 48, dtype="<u2").reshape(64, 48), tile=(32, 16))
        w.write(np.arange(32 * 32, dtype="u1").reshape(32, 32), tile=(16, 16))
    return p


def grib_fields(d: Path) -> Path:
    """GRIB messages of three fields, of three kinds of level and two variables: three files of
    refkv's corpus, one after another, as GRIB files are messages one after another."""
    p = d / "fields.grib2"
    fixtures = paths.of("grib").fixtures
    p.write_bytes(b"".join((fixtures / n).read_bytes()
                           for n in ("grib_fields_3to7.grib2", "grib_cfs_wind.grib2", "grib_ecmwf_2t.grib2")))
    return p


def grib_heights(d: Path) -> Path:
    """The GRIB fields, and a copy of the last message, a temperature 2 m above ground, made a dew
    point 10 m above ground: two variables at heights of their own, which gribberish gives a
    dimension each (`hag_0`, `hag_1`), and with `accumulate_dims` one between them."""
    p = grib_fields(d)
    message = bytearray((paths.of("grib").fixtures / "grib_ecmwf_2t.grib2").read_bytes())
    product = 126  # section 4, the product definition, of template 4.0
    # discipline 0 (meteorological); section 4 of template 0, parameter 0.0.0 (temperature), at a
    # height above ground (surface type 103) of scale factor 0
    assert (message[6], message[product + 4], message[product + 7:product + 11],
            message[product + 22:product + 24]) == (0, 4, bytes(4), bytes([103, 0]))
    message[product + 10] = 6  # parameter 0.0.6, dew point temperature
    message[product + 24:product + 28] = (10).to_bytes(4, "big")  # first fixed surface's value, m
    p.write_bytes(p.read_bytes() + message)
    return p


def icechunk_history(d: Path) -> Path:
    """The Icechunk repository with a second commit on `main` that changes the root's attributes;
    its first snapshot tagged `first`, on the branch `other`, and its id in the file `snapshot`."""
    p = icechunk_repository(d)
    access: dict[str, Any] = {d.as_uri() + "/": icechunk.credentials.LocalFileSystemAccess}
    repo = icechunk.Repository.open(icechunk.local_filesystem_storage(str(p)), authorize_virtual_chunk_access=access)
    first = repo.lookup_branch("main")
    repo.create_tag("first", first)
    repo.create_branch("other", first)
    session = repo.writable_session("main")
    zarr.open_group(session.store, mode="r+").attrs["title"] = "second"
    session.commit("second")
    (d / "snapshot").write_text(first)
    return p


here = {"header_url": lambda p: (p.parent / "headers" / "elsewhere.hdr").as_uri()}
root = {"fs_root": lambda p: p.parent.parent.as_uri()}
snapshot = {"snapshot_id": lambda p: (p.parent / "snapshot").read_text()}

CASES = {
    "netCDF4 chunked and gzip": Case(netcdf4, HDFParser),
    "netCDF4 packed with fill": Case(netcdf4_packed, HDFParser),
    "netCDF4 vlen strings": Case(netcdf4_strings, HDFParser),
    "netCDF4 in a group": Case(netcdf4_group, HDFParser, {"group": "g"}),
    "HDF5 without dimension scales": Case(hdf5_plain, HDFParser),
    "HDF5 unnamed dimensions": Case(hdf5_unnamed, HDFParser),
    "HDF5 compound dataset": Case(hdf5_compound, HDFParser),
    "HDF5 links": Case(hdf5_links, HDFParser),
    "HDF5 links and references": Case(functools.partial(hdf5_links, references=True), HDFParser,
                                      {"links_and_references": True}),
    "HDF5 external storage": Case(hdf5_external, HDFParser),
    "HDF5 file refkv reads as IMS": Case(copied("ims/ims_2d_no_metadata.ims"), HDFParser),
    "HDF5 drop_variables": Case(netcdf4, HDFParser, {"drop_variables": ["p"]}),
    "HDF5 drop_variables at the root": Case(hdf5_names_twice, HDFParser, {"drop_variables": ["p", "h"]}),
    "netCDF3": Case(netcdf3, NetCDF3Parser),
    "netCDF3 skip_variables": Case(netcdf3, NetCDF3Parser, {"skip_variables": ["lat"]},
                                   ours={"skip_variables": ["lat"]}),
    "FITS image": Case(fits_image, FITSParser),
    "FITS extensions": Case(fits_extensions, FITSParser),
    "FITS skip_variables": Case(fits_extensions, FITSParser, {"skip_variables": ["SCI"]},
                                ours={"skip_variables": ["SCI"]}),
    "Zarr v2 directory": Case(zarr_v2, ZarrParser),
    "Zarr v3 directory": Case(zarr_v3, ZarrParser),
    "Zarr v3 skip_variables": Case(zarr_v3, ZarrParser, {"skip_variables": ["p"]}, ours={"skip_variables": ["p"]}),
    "Zarr v3 group": Case(zarr_v3_group, ZarrParser, {"group": "g"}, group="g"),
    "zipped Zarr v3": Case(zipped_zarr_v3, ZippedZarrParser),
    "zipped Zarr v3 skip_variables": Case(zipped_zarr_v3, ZippedZarrParser, {"skip_variables": ["p"]},
                                          ours={"skip_variables": ["p"]}),
    "zipped Zarr v3 group": Case(zipped_zarr_v3_group, ZippedZarrParser, {"group": "g"}, group="g"),
    "ENVI": Case(envi, ENVIParser),
    "ENVI of bands": Case(envi_bands, ENVIParser),
    "ENVI as one chunk": Case(envi_bands, ENVIParser, {"split_chunks_along_outer_axis": False}),
    "ENVI header elsewhere": Case(envi_header_elsewhere, ENVIParser, located=here),
    "HDF4": Case(hdf4, HDF4Parser),
    "HDF4 skip_variables": Case(hdf4, HDF4Parser, {"skip_variables": ["mask"]}, ours={"skip_variables": ["mask"]}),
    "TIFF": Case(tiff, VirtualTIFF),
    "TIFF of two images": Case(tiff_pages, VirtualTIFF),
    "TIFF ifd": Case(tiff_pages, VirtualTIFF, {"ifd": 1}),
    "TIFF nested": Case(tiff_pages, VirtualTIFF, {"ifd_layout": "nested"}),
    "GRIB": Case(grib_fields, GribberishParser),
    "GRIB only_variables": Case(grib_fields, GribberishParser, {"only_variables": ["ugrd"]}),
    "GRIB drop_variables": Case(grib_fields, GribberishParser, {"drop_variables": ["ugrd"]},
                                ours={"skip_variables": ["ugrd"]}),
    "GRIB filter_by_attrs": Case(grib_fields, GribberishParser, {"filter_by_attrs": {"standard_name": "temperature"}}),
    "GRIB filter_by_variable_attrs": Case(grib_fields, GribberishParser, {
        "filter_by_variable_attrs": {"tmp": {"fixed_surface_type": "ground or water surface"}}}),
    "GRIB perserve_dims": Case(grib_fields, GribberishParser, {"perserve_dims": ["hag"]}),
    "GRIB accumulate_dims": Case(grib_heights, GribberishParser, {"accumulate_dims": True, "perserve_dims": ["hag"]}),
    "GRIB collapse_groups": Case(grib_fields, GribberishParser, {"collapse_groups": True}),
    "GRIB adjust_longitude_range": Case(grib_fields, GribberishParser, {"adjust_longitude_range": True}),
    "GRIB north_up": Case(copied("grib/grib_scan_40.grib2"), GribberishParser, {"north_up": True}),
    "kerchunk JSON": Case(kerchunk_json, KerchunkJSONParser),
    "kerchunk JSON fs_root": Case(functools.partial(kerchunk_json, refs=relative), KerchunkJSONParser, located=root),
    "kerchunk JSON skip_variables": Case(kerchunk_json, KerchunkJSONParser, {"skip_variables": ["p"]},
                                         ours={"skip_variables": ["p"]}),
    "kerchunk JSON group": Case(functools.partial(kerchunk_json, refs=grouped_references), KerchunkJSONParser,
                                {"group": "g"}, group="g"),
    "kerchunk Parquet": Case(kerchunk_parquet, KerchunkParquetParser),
    "kerchunk Parquet fs_root": Case(functools.partial(kerchunk_parquet, refs=relative), KerchunkParquetParser,
                                     located=root),
    "kerchunk Parquet skip_variables": Case(kerchunk_parquet, KerchunkParquetParser, {"skip_variables": ["p"]},
                                            ours={"skip_variables": ["p"]}),
    "Icechunk": Case(icechunk_repository, IcechunkParser),
    "Icechunk skip_variables": Case(icechunk_repository, IcechunkParser, {"skip_variables": ["p"]},
                                    ours={"skip_variables": ["p"]}),
    "Icechunk group": Case(functools.partial(icechunk_repository, group="g"), IcechunkParser, {"group": "g"},
                           group="g"),
    "Icechunk tag": Case(icechunk_history, IcechunkParser, {"tag": "first"}),
    "Icechunk branch": Case(icechunk_history, IcechunkParser, {"branch": "other"}),
    "Icechunk snapshot_id": Case(icechunk_history, IcechunkParser, located=snapshot),
    "DMR++": Case(dmrpp, DMRPPParser),
    "DMR++ group": Case(dmrpp, DMRPPParser, {"group": "h"}, group="h"),
    "DMR++ skip_variables": Case(dmrpp, DMRPPParser, {"skip_variables": ["s"]}, ours={"skip_variables": ["s"]}),
}

PARSERS = (HDFParser, NetCDF3Parser, FITSParser, ZarrParser, ZippedZarrParser, ENVIParser, HDF4Parser, DMRPPParser,
           KerchunkJSONParser, KerchunkParquetParser, IcechunkParser, VirtualTIFF, GribberishParser)
"""Every parser VirtualiZarr ships, and the external ones its documentation names."""

UNCOMPARED = {
    (HDFParser, "reader_factory"): "how the file's bytes are read, not what is presented",
    (HDF4Parser, "reader_options"): "fsspec's options for reading the file",
    (KerchunkParquetParser, "reader_options"): "fsspec's options for reading the references",
    (IcechunkParser, "batch_size"): "how many chunk references are read at a time",
    (GribberishParser, "use_index"): "message offsets read from a sidecar index rather than the file, for the same "
                                     "output",
    (FITSParser, "group"): "FITS files are flat: it takes only the root",
    (NetCDF3Parser, "group"): "netCDF3 files are flat: it takes only the root",
    (HDF4Parser, "group"): "it takes only the root",
    (KerchunkParquetParser, "group"): "VirtualiZarr defect: it reads references through fsspec's LazyReferenceMapper, "
                                      "which fails (KeyError '<group>/.zarray') on references of any nested group",
}
"""The options no case gives, and why: they do not change the output, or VirtualiZarr's parser
fails on every input they would change."""


def unless(case: str) -> str:
    """The options of `case` that refkv is not given, as a gap's reason names them."""
    names = CASES[case].untranslated
    return f"; and its options {', '.join(names)}, which RefkvParser does not take" if names else ""


NEEDED: dict[tuple[str, str], tuple[type[Exception], str]] = {
    ("HDF5 links and references", "links_and_references"): (NotImplementedError, "links_and_references=True"),
    ("ENVI header elsewhere", "header_url"): (FileNotFoundError, "Could not find an ENVI"),
    ("kerchunk JSON fs_root", "fs_root"): (ValueError, "fs_root was not specified"),
    ("kerchunk Parquet fs_root", "fs_root"): (ValueError, "fs_root was not specified"),
}
"""The options of a case without which VirtualiZarr's parser fails on its fixture, and what it
raises, by its type and a pattern of its message: the object references it cannot read without
`links_and_references`, the header it does not find beside the data file, the relative file names
it cannot resolve without `fs_root`."""

ALL = "*"
KNOWN_GAPS: dict[tuple[str, str], Gap] = {
    **{(c, "dimension names"): Gap("VirtualiZarr defect: HDFParser names each axis without a dimension scale "
                                   "phony_dim_<axis>, which gives one name two sizes in a group; refkv numbers them "
                                   "across the file by size, as netCDF-4 does")
       for c in ("HDF5 unnamed dimensions", "HDF5 links", "HDF5 drop_variables at the root")},
    ("HDF5 links and references", ALL): Gap("Options: HDFParser(links_and_references=True), which writes links and "
                                            "object references under the links_references and ref conventions, "
                                            "where refkv writes its own _LINKS and _REFERENCE: refkv's HDFParser "
                                            "does not take it yet", NotImplementedError),
    ("HDF5 file refkv reads as IMS", ALL): Gap("Parsers: an HDF5 file refkv's HDF5 reader assigns another profile "
                                             "by its content (chosen_by hdf5), which refkv's HDFParser refuses",
                                             Rejected),
    **{("HDF5 external storage", a): Gap("VirtualiZarr defect: HDFParser reads a dataset in external storage as its "
                                         "fill value; refkv references the external file")
       for a in ("byte ranges", "values")},
    ("ENVI header elsewhere", ALL): Gap("Options: ENVIParser(header_url=...) of a header in another directory, or "
                                        "not named after the data file: refkv reads a raster from its header, and "
                                        "finds the data file beside it by its name", Rejected),
    **{(c, "fill value"): Gap("VirtualiZarr defect: HDF4Parser gives a dataset of no fill value the fill 0, where "
                              "HDF4 reads an unwritten element as its type's default fill (-32767, 129)")
       for c in ("HDF4", "HDF4 skip_variables")},
    **{(c, a): Gap("Parsers: HDF4, which refkv presents as its own output")
       for c in ("HDF4", "HDF4 skip_variables") for a in ("dimension names", "attributes", "root attributes")},
    **{("TIFF", a): Gap("Parsers: TIFF, which refkv presents as its own output")
       for a in ("attributes", "root attributes")},
    **{("TIFF of two images", a): Gap("Parsers: TIFF, which refkv presents as its own output, its first image alone")
       for a in ("arrays", "attributes", "root attributes")},
    **{("TIFF ifd", a): Gap("Parsers: TIFF, and VirtualTIFF(ifd=...)") for a in ASPECTS if a != "groups"},
    ("TIFF nested", ALL): Gap("Parsers: TIFF, and VirtualTIFF(ifd_layout='nested')"),
    **{(c, ALL): Gap(f"Parsers: GRIB, which refkv presents as its own output{unless(c)}")
       for c in CASES if c.startswith("GRIB")},
    **{(c, ALL): Gap(f"Parsers: kerchunk JSON and Parquet, which refkv does not read{unless(c)}", Rejected)
       for c in CASES if c.startswith("kerchunk")},
    **{(c, ALL): Gap(f"Parsers: Icechunk, which refkv does not read{unless(c)}", Rejected)
       for c in CASES if c.startswith("Icechunk")},
    **{(c, ALL): Gap(f"Parsers: DMR++, which refkv does not read{unless(c)}", Rejected)
       for c in CASES if c.startswith("DMR++")},
}
"""The differences #271 tracks, by (case, aspect), `*` for every aspect of a case: the heading of
its item, then what differs."""


def gap(case: str, aspect: str) -> Gap | None:
    return KNOWN_GAPS.get((case, aspect)) or KNOWN_GAPS.get((case, ALL))


def params() -> list[Any]:
    out = []
    for case in CASES:
        for aspect in ASPECTS:
            g = gap(case, aspect)
            marks = [pytest.mark.xfail(strict=True, reason=g.reason, raises=g.raises)] if g else []
            out.append(pytest.param(case, aspect, id=f"{case}: {aspect}", marks=marks))
    return out


@pytest.fixture(scope="session")
def registry() -> ObjectStoreRegistry:
    return ObjectStoreRegistry({"file://": LocalStore(prefix="/")})


@pytest.fixture(scope="session")
def parsed(tmp_path_factory: pytest.TempPathFactory, registry: ObjectStoreRegistry) -> Callable[[str], Any]:
    """A case's ManifestStores, each parsed once a session: VirtualiZarr's parser's and refkv's,
    and, by each option the case gives VirtualiZarr's parser, its parser's without that option. An
    exception a parser raised stands in for its store, and is raised again by each comparison."""

    @functools.cache
    def parse(case: str) -> tuple[ManifestStore | Exception, ManifestStore | Exception,
                                  dict[str, ManifestStore | Exception]]:
        c = CASES[case]
        path = c.write(tmp_path_factory.mktemp("fixture"))

        def run(parser: Callable[[], Any]) -> ManifestStore | Exception:
            try:
                return parser()(path.as_uri(), registry)
            except Exception as e:  # noqa: BLE001 (raised again by every comparison)
                return e

        without = {n: run(functools.partial(c.theirs, path, n)) for n in sorted(c.named)}
        return run(functools.partial(c.theirs, path)), run(functools.partial(c.refkv, path)), without

    return parse


def manifest_ranges(manifest: Any) -> dict[str, tuple[str, int, int]]:
    return {k: (v["path"], v["offset"], v["length"]) for k, v in manifest.dict().items()}


def read(store: ManifestStore, name: str) -> np.ndarray:
    return np.asarray(zarr.open_array(store, path=name, mode="r", zarr_format=3)[...])


def codecs(array: Any) -> tuple[Any, list[Any]]:
    """An array's chunk grid and its codecs, as its metadata document writes them, without what
    only an encoder reads."""
    document = array.metadata.to_dict()

    def decoding(codec: dict[str, Any]) -> dict[str, Any]:
        configuration = {k: v for k, v in (codec.get("configuration") or {}).items() if k not in ENCODING_ONLY}
        return {**codec, "configuration": configuration}

    return document["chunk_grid"], [decoding(c) for c in document["codecs"]]


def groups(group: ManifestGroup, at: str = "") -> dict[str, dict[str, Any]]:
    """The attributes of every group below `group`, by its path from `group`."""
    out: dict[str, dict[str, Any]] = {}
    for name, child in group.groups.items():
        out[f"{at}{name}"] = dict(child.metadata.attributes)
        out |= groups(child, f"{at}{name}/")
    return out


def arrays(group: ManifestGroup, at: str = "") -> dict[str, Any]:
    """Every array of the hierarchy, by its path from `group`."""
    out = {f"{at}{name}": array for name, array in group.arrays.items()}
    for name, child in group.groups.items():
        out |= arrays(child, f"{at}{name}/")
    return out


def differences(theirs: ManifestStore, ours: ManifestStore, aspect: str) -> list[str]:
    a, b = arrays(theirs._group), arrays(ours._group)
    if aspect == "arrays":
        return [] if set(a) == set(b) else [(f"VirtualiZarr's only {sorted(set(a) - set(b))}, "
                                             f"refkv's only {sorted(set(b) - set(a))}")]
    if aspect == "codecs":
        out = []
        for name in sorted(set(a) & set(b)):
            cx, cy = (codecs(m) for m in (a[name], b[name]))
            if cx != cy:
                out.append(f"{name}: VirtualiZarr's {cx!r}, refkv's {cy!r}")
        return out if set(a) & set(b) else ["no array in common"]
    if aspect == "groups":
        x, y = groups(theirs._group), groups(ours._group)
        return [] if x == y else [f"VirtualiZarr's {x!r}, refkv's {y!r}"]
    if aspect == "root attributes":
        x = theirs._group.metadata.attributes
        y = ours._group.metadata.attributes
        return [] if x == y else [f"VirtualiZarr's {x!r}, refkv's {y!r}"]
    common = sorted(set(a) & set(b))
    if not common:
        return ["no array in common"]
    out = []
    for name in common:
        x, y = a[name], b[name]
        if aspect == "shape":
            same, shown = x.metadata.shape == y.metadata.shape, (x.metadata.shape, y.metadata.shape)
        elif aspect == "data type":
            # as the metadata document writes it: zarr-python's data type object also holds the
            # byte order of the dtype a parser built it from, which Zarr v3 gives the `bytes` codec
            dx, dy = (m.metadata.data_type.to_json(zarr_format=3) for m in (x, y))
            same, shown = dx == dy, (dx, dy)
        elif aspect == "fill value":
            same, shown = str(x.metadata.fill_value) == str(y.metadata.fill_value), (
                x.metadata.fill_value, y.metadata.fill_value)
        elif aspect == "dimension names":
            same, shown = x.metadata.dimension_names == y.metadata.dimension_names, (
                x.metadata.dimension_names, y.metadata.dimension_names)
        elif aspect == "attributes":
            same, shown = x.metadata.attributes == y.metadata.attributes, (
                x.metadata.attributes, y.metadata.attributes)
        elif aspect == "byte ranges":
            rx, ry = manifest_ranges(x.manifest), manifest_ranges(y.manifest)
            same, shown = rx == ry, (rx, ry)
        else:
            vx, vy = read(theirs, name), read(ours, name)
            same = vx.dtype == vy.dtype and np.array_equal(vx, vy, equal_nan=vx.dtype.kind in "fc")
            shown = (vx, vy)
        if not same:
            out.append(f"{name}: VirtualiZarr's {shown[0]!r}, refkv's {shown[1]!r}")
    return out


@pytest.mark.parametrize(("case", "aspect"), params())
def test_parity(parsed: Callable[[str], Any], case: str, aspect: str) -> None:
    theirs, ours, _ = parsed(case)
    if isinstance(theirs, Exception):
        pytest.fail(f"VirtualiZarr's parser failed, so there is nothing to compare: {theirs!r}")
    if isinstance(ours, Exception):
        raise ours
    assert differences(theirs, ours, aspect) == []


@pytest.mark.parametrize(("case", "option"), [pytest.param(c, n, id=f"{c}: {n}")
                                               for c in CASES for n in sorted(CASES[c].named)])
def test_each_option_of_a_case_changes_virtualizarr_s_output(parsed: Callable[[str], Any], case: str,
                                                              option: str) -> None:
    """VirtualiZarr's parser presents the case's fixture otherwise with each of the case's options
    than with the others alone, or fails without it as `NEEDED` says, so that the case compares
    each option, not stores that ignore it."""
    theirs, _, without = parsed(case)
    assert not isinstance(theirs, Exception), theirs
    assert arrays(theirs._group), "the case's options leave VirtualiZarr's parser nothing to present"
    if (case, option) in NEEDED:
        raised, message = NEEDED[(case, option)]
        assert isinstance(without[option], raised), without[option]
        assert re.search(message, str(without[option])), without[option]
        return
    assert not isinstance(without[option], Exception), without[option]
    assert any(differences(without[option], theirs, aspect) for aspect in ASPECTS)


def test_a_case_with_a_drop_in_gives_refkv_parser_nothing() -> None:
    """A case whose parser refkv has a drop-in for gives `RefkvParser` neither `group` nor `ours`,
    which only `RefkvParser` would be given."""
    assert [c for c, case in CASES.items() if case.drop_in is not None and (case.group or case.ours)] == []


def test_each_needed_option_is_one_of_its_case_s() -> None:
    assert [k for k in NEEDED if k[0] not in CASES or k[1] not in CASES[k[0]].named] == []


@pytest.mark.parametrize("parser", PARSERS, ids=[p.__name__ for p in PARSERS])
def test_every_option_of_every_parser_is_compared(parser: Callable[..., Any]) -> None:
    """Each option of each parser is given by a case of that parser, or is one that does not change
    the output: an empty KNOWN_GAPS is then full parity."""
    options = [n for n, p in inspect.signature(parser).parameters.items() if p.kind is not p.VAR_KEYWORD]
    given = {n for c in CASES.values() if c.parser is parser for n in c.named}
    assert [n for n in options if n not in given and (parser, n) not in UNCOMPARED] == []
    assert [n for (p, n) in UNCOMPARED if p is parser and n not in options] == []


@pytest.mark.parametrize("case", [c for c in CASES if (c, ALL) in KNOWN_GAPS])
def test_a_gap_of_a_whole_case_names_the_options_refkv_is_not_given(case: str) -> None:
    """A case whose every aspect is a gap names each option refkv's parser is not given, so that
    the gap stays open until refkv takes the option, and not only the format."""
    named = set(re.findall(r"\w+", KNOWN_GAPS[(case, ALL)].reason))
    assert [n for n in CASES[case].untranslated if n not in named] == []


@pytest.mark.parametrize("header", ["e.hdr", "e.img.hdr"])
def test_envi_by_data_file(tmp_path: Path, registry: ObjectStoreRegistry, header: str) -> None:
    """RefkvParser, given an ENVI raster's data file as ENVIParser is, finds the header beside
    it by either of ENVIParser's conventions, and gives the same array whatever its name."""
    data = envi(tmp_path)
    (tmp_path / "e.hdr").rename(tmp_path / header)
    theirs = ENVIParser()(data.as_uri(), registry)
    ours = RefkvParser()(data.as_uri(), registry)
    [(x_name, x)] = theirs._group.arrays.items()
    [(y_name, y)] = ours._group.arrays.items()
    assert (y.metadata.shape, str(y.metadata.data_type)) == (x.metadata.shape, str(x.metadata.data_type))
    assert manifest_ranges(y.manifest) == manifest_ranges(x.manifest)
    np.testing.assert_array_equal(read(ours, y_name), read(theirs, x_name), strict=True)


def test_numpy_floor() -> None:
    """refkv's lowest numpy is no higher than VirtualiZarr's, so replacing its parsers does not
    raise VirtualiZarr's."""

    def floor(requirements: list[str]) -> str:
        numpy = next(r for r in map(Requirement, requirements) if r.name == "numpy" and not r.marker)
        return next(s.version for s in numpy.specifier if s.operator == ">=")

    ours = tomllib.loads(paths.PYPROJECT.read_text())["project"]["dependencies"]
    theirs = requires("virtualizarr") or []
    assert Version(floor(ours)) <= Version(floor(theirs))
