"""refkv's VirtualiZarr parser against VirtualiZarr's own, on generated fixtures.

The goal of https://github.com/d-v-b/refkv/issues/271 is full feature parity: refkv replaces
every parser VirtualiZarr ships or documents, option for option. Each fixture is parsed twice: by
a VirtualiZarr parser, with the options of the case (each of VirtualiZarr's own parsers, and the
external ones its documentation names for TIFF and GRIB, virtual-tiff and gribberish), and by
`refkv.virtualizarr.RefkvParser`, with its default layout. The two ManifestStores are compared
aspect by aspect: which arrays they hold, at every level of the hierarchy, and for each array both
hold its shape, data type, fill value, dimension names, attributes, chunk byte ranges and decoded
values, and the root group's attributes. Each difference that https://github.com/d-v-b/refkv/issues/271 tracks is a
strict xfail in `KNOWN_GAPS`, its reason naming the gap, so that the test fails once the gap
closes and the entry has to go. `just virtualizarr-parity` runs it, and CI's `virtualizarr-parity`
job.
"""

from __future__ import annotations

import functools
import json
import shutil
import sys
import tomllib
from collections.abc import Callable
from dataclasses import dataclass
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

from refkv.errors import Rejected
from refkv.virtualizarr import RefkvParser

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
           "byte ranges", "values", "root attributes", "groups")
"""What is compared. `arrays` is the arrays each store holds, `root attributes` the root
group's attributes, `groups` the groups below the root each holds and the attributes of each, and
the rest each array both stores hold."""


@dataclass(frozen=True)
class Case:
    """A fixture: the function that writes it into a directory and returns its path, and the
    VirtualiZarr parser of its format with the case's options, made from the fixture's path."""

    write: Callable[[Path], Path]
    parser: Callable[[Path], Any]
    group: str | None = None
    ours: Callable[[], Any] | None = None
    """refkv's parser with the options that are the case's, where they are named otherwise; None for
    `RefkvParser(group=group)`."""
    absent: tuple[str, ...] = ()
    """Arrays the case's options leave out, which VirtualiZarr's store must not hold: that the
    options take effect."""


def by(parser: Callable[..., Any], **options: Any) -> Callable[[Path], Any]:
    """A parser made with `options` whatever the fixture."""
    return lambda _: parser(**options)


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
    """A dataset, and a hard link and a soft link to it in a group; with `references`, object
    references to it too, which HDFParser reads only with `links_and_references`."""
    p = d / "links.h5"
    with h5py.File(p, "w") as f:
        a = f.create_dataset("a", data=np.arange(4.0))
        g = f.create_group("g")
        g["hard"] = a
        g["soft"] = h5py.SoftLink("/a")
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


def references(d: Path) -> dict[str, Any]:
    """kerchunk's references to the netCDF4 fixture, written beside them."""
    source = netcdf4(d)
    # no chunk inlined: every reference names the file, by its path, which is made its URL
    refs = SingleHdf5ToZarr(str(source), inline_threshold=0).translate()
    assert isinstance(refs, dict)
    named = json.dumps(refs)
    assert f'"{source}"' in named
    return json.loads(named.replace(f'"{source}"', f'"{source.as_uri()}"'))


def kerchunk_json(d: Path) -> Path:
    p = d / "refs.json"
    p.write_text(json.dumps(references(d)))
    return p


def kerchunk_relative(d: Path) -> Path:
    """kerchunk's references with the file named relative to a root (KerchunkJSONParser's
    `fs_root`)."""
    named = json.dumps(references(d))
    uri = f'"{(d / "nc4.nc").as_uri()}"'
    assert uri in named
    refs = json.loads(named.replace(uri, '"nc4.nc"'))
    p = d / "relative.json"
    p.write_text(json.dumps(refs))
    return p


def kerchunk_parquet(d: Path) -> Path:
    p = d / "refs.parq"
    refs_to_dataframe(references(d), str(p))
    return p


def icechunk_repository(d: Path) -> Path:
    """An Icechunk repository of the netCDF4 fixture's virtual chunks, written through
    VirtualiZarr from HDFParser's reading of it."""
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
    store.to_virtual_dataset().vz.to_icechunk(session.store)
    session.commit("parity")
    return p


def dmrpp(d: Path) -> Path:
    """A DMR++ document of the HDF5 fixture's chunked dataset, its chunks as HDF5 places them."""
    source = hdf5_plain(d)
    with h5py.File(source) as f:
        ds = f["a"].id
        chunks = [ds.get_chunk_info(i) for i in range(ds.get_num_chunks())]
    listed = "".join(f'<dmrpp:chunk offset="{c.byte_offset}" nBytes="{c.size}" '
                     f'chunkPositionInArray="[{c.chunk_offset[0]},{c.chunk_offset[1]}]"/>' for c in chunks)
    p = d / "plain.h5.dmrpp"
    p.write_text(
        '<?xml version="1.0" encoding="ISO-8859-1"?>\n'
        '<Dataset xmlns="http://xml.opendap.org/ns/DAP/4.0#" xmlns:dmrpp="http://xml.opendap.org/dap/dmrpp/1.0.0#" '
        f'dapVersion="4.0" dmrVersion="1.0" name="plain.h5" dmrpp:href="{source.as_uri()}" dmrpp:version="3.21.1-451">'
        '<Dimension name="y" size="4"/><Dimension name="x" size="4"/>'
        '<Float64 name="a"><Dim name="/y"/><Dim name="/x"/>'
        '<dmrpp:chunks fillValue="0" byteOrder="LE"><dmrpp:chunkDimensionSizes>2 2</dmrpp:chunkDimensionSizes>'
        f'{listed}</dmrpp:chunks></Float64></Dataset>\n')
    return p


def hdf5_unnamed(d: Path) -> Path:
    """Two datasets of unnamed dimensions, the second in a group."""
    p = d / "unnamed.h5"
    with h5py.File(p, "w") as f:
        f.create_dataset("a", data=np.arange(4.0))
        f.create_group("g").create_dataset("b", data=np.arange(2.0))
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
    """GRIB messages of three fields, of two levels and two variables: three files of refkv's
    corpus, one after another, as GRIB files are messages one after another."""
    p = d / "fields.grib2"
    fixtures = paths.of("grib").fixtures
    p.write_bytes(b"".join((fixtures / n).read_bytes()
                           for n in ("grib_fields_3to7.grib2", "grib_cfs_wind.grib2", "grib_ecmwf_2t.grib2")))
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


CASES = {
    "netCDF4 chunked and gzip": Case(netcdf4, by(HDFParser)),
    "netCDF4 packed with fill": Case(netcdf4_packed, by(HDFParser)),
    "netCDF4 vlen strings": Case(netcdf4_strings, by(HDFParser)),
    "netCDF4 in a group": Case(netcdf4_group, by(HDFParser, group="g"), group="g"),
    "HDF5 without dimension scales": Case(hdf5_plain, by(HDFParser)),
    "HDF5 unnamed dimensions": Case(hdf5_unnamed, by(HDFParser)),
    "HDF5 compound dataset": Case(hdf5_compound, by(HDFParser)),
    "HDF5 links": Case(hdf5_links, by(HDFParser)),
    "HDF5 links and references": Case(functools.partial(hdf5_links, references=True),
                                      by(HDFParser, links_and_references=True)),
    "HDF5 external storage": Case(hdf5_external, by(HDFParser)),
    "HDF5 drop_variables": Case(netcdf4, by(HDFParser, drop_variables=["p"]),
                                ours=lambda: RefkvParser(skip_variables=["p"]), absent=("p",)),
    "netCDF3": Case(netcdf3, by(NetCDF3Parser)),
    "netCDF3 skip_variables": Case(netcdf3, by(NetCDF3Parser, skip_variables=["lat"]),
                                   ours=lambda: RefkvParser(skip_variables=["lat"]), absent=("lat",)),
    "FITS image": Case(fits_image, by(FITSParser)),
    "FITS extensions": Case(fits_extensions, by(FITSParser)),
    "FITS skip_variables": Case(fits_extensions, by(FITSParser, skip_variables=["SCI"]),
                                ours=lambda: RefkvParser(skip_variables=["SCI"]), absent=("SCI",)),
    "Zarr v2 directory": Case(zarr_v2, by(ZarrParser)),
    "Zarr v3 directory": Case(zarr_v3, by(ZarrParser)),
    "Zarr v3 skip_variables": Case(zarr_v3, by(ZarrParser, skip_variables=["p"]),
                                   ours=lambda: RefkvParser(skip_variables=["p"]), absent=("p",)),
    "Zarr v3 group": Case(zarr_v3_group, by(ZarrParser, group="g"), group="g"),
    "zipped Zarr v3": Case(zipped_zarr_v3, by(ZippedZarrParser)),
    "zipped Zarr v3 skip_variables": Case(zipped_zarr_v3, by(ZippedZarrParser, skip_variables=["p"]),
                                          ours=lambda: RefkvParser(skip_variables=["p"]), absent=("p",)),
    "zipped Zarr v3 group": Case(zipped_zarr_v3_group, by(ZippedZarrParser, group="g"), group="g"),
    "ENVI": Case(envi, by(ENVIParser)),
    "ENVI of bands": Case(envi_bands, by(ENVIParser)),
    "ENVI as one chunk": Case(envi_bands, by(ENVIParser, split_chunks_along_outer_axis=False)),
    "ENVI header elsewhere": Case(envi_header_elsewhere, lambda p: ENVIParser(
        header_url=(p.parent / "headers" / "elsewhere.hdr").as_uri())),
    "HDF4": Case(hdf4, by(HDF4Parser)),
    "HDF4 skip_variables": Case(hdf4, by(HDF4Parser, skip_variables=["mask"]),
                                ours=lambda: RefkvParser(skip_variables=["mask"]), absent=("mask",)),
    "TIFF": Case(tiff, by(VirtualTIFF)),
    "TIFF of two images": Case(tiff_pages, by(VirtualTIFF)),
    "TIFF ifd": Case(tiff_pages, by(VirtualTIFF, ifd=1)),
    "TIFF nested": Case(tiff_pages, by(VirtualTIFF, ifd_layout="nested")),
    "GRIB": Case(grib_fields, by(GribberishParser)),
    "GRIB only_variables": Case(grib_fields, by(GribberishParser, only_variables=["ugrd"])),
    "GRIB drop_variables": Case(grib_fields, by(GribberishParser, drop_variables=["ugrd"]),
                                ours=lambda: RefkvParser(skip_variables=["ugrd"])),
    "GRIB collapse_groups": Case(grib_fields, by(GribberishParser, collapse_groups=True)),
    "GRIB adjust_longitude_range": Case(grib_fields, by(GribberishParser, adjust_longitude_range=True)),
    "GRIB north_up": Case(grib_fields, by(GribberishParser, north_up=True)),
    "kerchunk JSON": Case(kerchunk_json, by(KerchunkJSONParser)),
    "kerchunk JSON under fs_root": Case(kerchunk_relative, lambda p: KerchunkJSONParser(fs_root=p.parent.as_uri())),
    "kerchunk JSON skip_variables": Case(kerchunk_json, by(KerchunkJSONParser, skip_variables=["p"]),
                                         ours=lambda: RefkvParser(skip_variables=["p"]), absent=("p",)),
    "kerchunk Parquet": Case(kerchunk_parquet, by(KerchunkParquetParser)),
    "kerchunk Parquet skip_variables": Case(kerchunk_parquet, by(KerchunkParquetParser, skip_variables=["p"]),
                                            ours=lambda: RefkvParser(skip_variables=["p"]), absent=("p",)),
    "Icechunk": Case(icechunk_repository, by(IcechunkParser)),
    "Icechunk skip_variables": Case(icechunk_repository, by(IcechunkParser, skip_variables=["p"]),
                                    ours=lambda: RefkvParser(skip_variables=["p"]), absent=("p",)),
    "Icechunk tag": Case(icechunk_history, by(IcechunkParser, tag="first")),
    "Icechunk branch": Case(icechunk_history, by(IcechunkParser, branch="other")),
    "Icechunk snapshot_id": Case(icechunk_history,
                                 lambda p: IcechunkParser(snapshot_id=(p.parent / "snapshot").read_text())),
    "DMR++": Case(dmrpp, by(DMRPPParser)),
}

ALL = "*"
KNOWN_GAPS: dict[tuple[str, str], Gap] = {
    **{(c, "groups"): Gap("Inputs not compared yet: HDFParser presents a hard or soft link to a dataset as an "
                          "array of its own; refkv records the links in the group's _LINKS attribute")
       for c in ("HDF5 links", "HDF5 links and references")},
    ("HDF5 links", "arrays"): Gap("Inputs not compared yet: HDFParser presents a hard or soft link to a dataset "
                                  "as an array of its own; refkv records the links in the group's _LINKS attribute"),
    **{(c, "dimension names"): Gap("Inputs not compared yet: refkv numbers unnamed HDF5 dimensions across the file, "
                                   "HDFParser within each dataset")
       for c in ("HDF5 unnamed dimensions", "HDF5 links and references")},
    **{("HDF5 links and references", a): Gap("Options: HDFParser(links_and_references=True) writes object references "
                                             "under the ref convention, where refkv writes its own")
       for a in ("attributes", "byte ranges", "values", "root attributes")},
    **{("HDF5 external storage", a): Gap("VirtualiZarr defect: HDFParser reads a dataset in external storage as its "
                                         "fill value; refkv references the external file")
       for a in ("byte ranges", "values")},
    ("ENVI as one chunk", "byte ranges"): Gap("Options: ENVIParser(split_chunks_along_outer_axis=False)"),
    ("ENVI header elsewhere", ALL): Gap("Options: ENVIParser(header_url=...)", Rejected),
    **{(c, a): Gap("Parsers: HDF4, which refkv presents as its own output")
       for c in ("HDF4", "HDF4 skip_variables")
       for a in ("fill value", "dimension names", "attributes", "root attributes")},
    **{("TIFF", a): Gap("Parsers: TIFF, which refkv presents as its own output")
       for a in ("attributes", "root attributes")},
    **{("TIFF of two images", a): Gap("Parsers: TIFF, which refkv presents as its own output, its first image alone")
       for a in ("arrays", "attributes", "root attributes")},
    **{("TIFF ifd", a): Gap("Parsers: TIFF, and VirtualTIFF(ifd=...)") for a in ASPECTS if a != "groups"},
    ("TIFF nested", ALL): Gap("Parsers: TIFF, and VirtualTIFF(ifd_layout='nested')"),
    **{(c, ALL): Gap("Parsers: GRIB, which refkv presents as its own output")
       for c in CASES if c.startswith("GRIB")},
    **{(c, ALL): Gap("Parsers: kerchunk JSON and Parquet, which refkv does not read", Rejected)
       for c in CASES if c.startswith("kerchunk")},
    **{(c, ALL): Gap("Parsers: Icechunk, which refkv does not read", Rejected)
       for c in CASES if c.startswith("Icechunk")},
    ("DMR++", ALL): Gap("Parsers: DMR++, which refkv does not read", Rejected),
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
    """The two parsers' ManifestStores for a case, each parsed once a session; an exception a
    parser raised stands in for its store, and is raised again by each comparison."""

    @functools.cache
    def parse(case: str) -> tuple[ManifestStore | Exception, ManifestStore | Exception]:
        c = CASES[case]
        results: list[ManifestStore | Exception] = []
        path = c.write(tmp_path_factory.mktemp("fixture"))
        for parser in (c.parser(path), c.ours() if c.ours else RefkvParser(group=c.group)):
            try:
                results.append(parser(path.as_uri(), registry))
            except Exception as e:  # noqa: BLE001 (raised again by every comparison)
                results.append(e)
        return results[0], results[1]

    return parse


def manifest_ranges(manifest: Any) -> dict[str, tuple[str, int, int]]:
    return {k: (v["path"], v["offset"], v["length"]) for k, v in manifest.dict().items()}


def read(store: ManifestStore, name: str) -> np.ndarray:
    return np.asarray(zarr.open_array(store, path=name, mode="r", zarr_format=3)[...])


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
    theirs, ours = parsed(case)
    if isinstance(theirs, Exception):
        pytest.fail(f"VirtualiZarr's parser failed, so there is nothing to compare: {theirs!r}")
    if isinstance(ours, Exception):
        raise ours
    assert differences(theirs, ours, aspect) == []


@pytest.mark.parametrize("case", [c for c in CASES if CASES[c].absent])
def test_a_cases_options_take_effect(parsed: Callable[[str], Any], case: str) -> None:
    """VirtualiZarr's store holds none of the arrays the case's options leave out, so that the
    case compares the options, not two stores that ignore them."""
    theirs, _ = parsed(case)
    assert not isinstance(theirs, Exception), theirs
    assert set(CASES[case].absent).isdisjoint(arrays(theirs._group))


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
