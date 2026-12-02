"""The source and store classes, one per profile of the registry (spec/zarrify.md §1.7
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>):
written by tools/profiles.py from formats/*/profile.json (`just profiles`; `just sections`
checks that it is current). Edit the registry, not this file."""

from __future__ import annotations

from dataclasses import dataclass
from typing import ClassVar

from refkv.pipeline.options import Source, Store


@dataclass(frozen=True)
class CziSource(Source):
    """Zeiss CZI: a file the `czi` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "czi"


@dataclass(frozen=True)
class DicomSource(Source):
    """DICOM: a file the `dicom` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "dicom"


@dataclass(frozen=True)
class EnviSource(Source):
    """ENVI (NV5 Geospatial): a file the `envi` profile reads, its first bytes untested
    (`Source` lists its read options)."""

    profile: ClassVar[str] = "envi"


@dataclass(frozen=True)
class FitsSource(Source):
    """FITS: a file the `fits` profile reads, its first bytes untested (`Source` lists its read
    options)."""

    profile: ClassVar[str] = "fits"


@dataclass(frozen=True)
class FlacSource(Source):
    """FLAC (Free Lossless Audio Codec): a file the `flac` profile reads, its first bytes
    untested (`Source` lists its read options)."""

    profile: ClassVar[str] = "flac"


@dataclass(frozen=True)
class GribSource(Source):
    """WMO FM 92 GRIB edition 2 (WMO-No. 306, Manual on Codes, Volume I.2): a file the `grib`
    profile reads, its first bytes untested (`Source` lists its read options)."""

    profile: ClassVar[str] = "grib"


@dataclass(frozen=True)
class H5jSource(Source):
    """Janelia H5J: a file the `h5j` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "h5j"


@dataclass(frozen=True)
class Hdf4Source(Source):
    """HDF4 (the HDF Group's Hierarchical Data Format 4): a file the `hdf4` profile reads, its
    first bytes untested (`Source` lists its read options)."""

    profile: ClassVar[str] = "hdf4"


@dataclass(frozen=True)
class Hdf5Source(Source):
    """HDF5, NWB: a file the `hdf5` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "hdf5"


@dataclass(frozen=True)
class ImsSource(Source):
    """Imaris IMS: a file the `ims` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "ims"


@dataclass(frozen=True)
class LifSource(Source):
    """Leica LIF: a file the `lif` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "lif"


@dataclass(frozen=True)
class Mp3Source(Source):
    """MP3 (MPEG Layer III audio): a file the `mp3` profile reads, its first bytes untested
    (`Source` lists its read options)."""

    profile: ClassVar[str] = "mp3"


@dataclass(frozen=True)
class Mp4Source(Source):
    """MP4 and QuickTime (H.264, HEVC, AV1, VP9 and Motion JPEG video, AAC, HE-AAC, MP3 and PCM
    audio): a file the `mp4` profile reads, its first bytes untested (`Source` lists its read
    options)."""

    profile: ClassVar[str] = "mp4"


@dataclass(frozen=True)
class MrcSource(Source):
    """MRC2014: a file the `mrc` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "mrc"


@dataclass(frozen=True)
class N5Store(Store):
    """N5: a store the `n5` profile reads, its root's keys untested (`Store` lists its read
    options)."""

    profile: ClassVar[str] = "n5"


@dataclass(frozen=True)
class Nd2Source(Source):
    """Nikon ND2: a file the `nd2` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "nd2"


@dataclass(frozen=True)
class NdpiSource(Source):
    """Hamamatsu NDPI: a file the `ndpi` profile reads, its first bytes untested (`Source` lists
    its read options)."""

    profile: ClassVar[str] = "ndpi"


@dataclass(frozen=True)
class Netcdf3Source(Source):
    """netCDF classic (CDF-1), 64-bit offset (CDF-2) and 64-bit data (CDF-5): a file the
    `netcdf3` profile reads, its first bytes untested (`Source` lists its read options)."""

    profile: ClassVar[str] = "netcdf3"


@dataclass(frozen=True)
class NiftiSource(Source):
    """NIfTI-1 and NIfTI-2: a file the `nifti` profile reads, its first bytes untested (`Source`
    lists its read options)."""

    profile: ClassVar[str] = "nifti"


@dataclass(frozen=True)
class NpySource(Source):
    """NumPy NPY and NPZ (NEP 1): a file the `npy` profile reads, its first bytes untested
    (`Source` lists its read options)."""

    profile: ClassVar[str] = "npy"


@dataclass(frozen=True)
class NrrdSource(Source):
    """NRRD (Teem): a file the `nrrd` profile reads, its first bytes untested (`Source` lists
    its read options)."""

    profile: ClassVar[str] = "nrrd"


@dataclass(frozen=True)
class OmeZarrStore(Store):
    """OME-Zarr 0.4: a store the `ome-zarr` profile reads, its root's keys untested (`Store`
    lists its read options)."""

    profile: ClassVar[str] = "ome-zarr"


@dataclass(frozen=True)
class PnmSource(Source):
    """PNM (Netpbm): a file the `pnm` profile reads, its first bytes untested (`Source` lists
    its read options)."""

    profile: ClassVar[str] = "pnm"


@dataclass(frozen=True)
class PrecomputedStore(Store):
    """Neuroglancer precomputed: a store the `precomputed` profile reads, its root's keys
    untested (`Store` lists its read options)."""

    profile: ClassVar[str] = "precomputed"


@dataclass(frozen=True)
class QptiffSource(Source):
    """Akoya QPTIFF: a file the `qptiff` profile reads, its first bytes untested (`Source` lists
    its read options)."""

    profile: ClassVar[str] = "qptiff"


@dataclass(frozen=True)
class SafeSource(Source):
    """Sentinel-2 SAFE (Level-1C, Level-2A): a file the `safe` profile reads, its first bytes
    untested (`Source` lists its read options)."""

    profile: ClassVar[str] = "safe"


@dataclass(frozen=True)
class SafeStore(Store):
    """Sentinel-2 SAFE (Level-1C, Level-2A): a store the `safe` profile reads, its root's keys
    untested (`Store` lists its read options)."""

    profile: ClassVar[str] = "safe"


@dataclass(frozen=True)
class SafetensorsSource(Source):
    """safetensors (Hugging Face): a file the `safetensors` profile reads, its first bytes
    untested (`Source` lists its read options)."""

    profile: ClassVar[str] = "safetensors"


@dataclass(frozen=True)
class SafetensorsStore(Store):
    """safetensors (Hugging Face): a store the `safetensors` profile reads, its root's keys
    untested (`Store` lists its read options)."""

    profile: ClassVar[str] = "safetensors"


@dataclass(frozen=True)
class TiffSource(Source):
    """TIFF, OME-TIFF, Aperio SVS: a file the `tiff` profile reads, its first bytes untested
    (`Source` lists its read options)."""

    profile: ClassVar[str] = "tiff"


@dataclass(frozen=True)
class VsiSource(Source):
    """Olympus VSI: a file the `vsi` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "vsi"


@dataclass(frozen=True)
class Zarr2Store(Store):
    """Zarr v2: a store the `zarr2` profile reads, its root's keys untested (`Store` lists its
    read options)."""

    profile: ClassVar[str] = "zarr2"


@dataclass(frozen=True)
class Zarr3Source(Source):
    """Zarr v3: a file the `zarr3` profile reads, its first bytes untested (`Source` lists its
    read options)."""

    profile: ClassVar[str] = "zarr3"


@dataclass(frozen=True)
class Zarr3Store(Store):
    """Zarr v3: a store the `zarr3` profile reads, its root's keys untested (`Store` lists its
    read options)."""

    profile: ClassVar[str] = "zarr3"


# each class, by its name
CLASSES: dict[str, type[Source | Store]] = {
    "CziSource": CziSource,
    "DicomSource": DicomSource,
    "EnviSource": EnviSource,
    "FitsSource": FitsSource,
    "FlacSource": FlacSource,
    "GribSource": GribSource,
    "H5jSource": H5jSource,
    "Hdf4Source": Hdf4Source,
    "Hdf5Source": Hdf5Source,
    "ImsSource": ImsSource,
    "LifSource": LifSource,
    "Mp3Source": Mp3Source,
    "Mp4Source": Mp4Source,
    "MrcSource": MrcSource,
    "N5Store": N5Store,
    "Nd2Source": Nd2Source,
    "NdpiSource": NdpiSource,
    "Netcdf3Source": Netcdf3Source,
    "NiftiSource": NiftiSource,
    "NpySource": NpySource,
    "NrrdSource": NrrdSource,
    "OmeZarrStore": OmeZarrStore,
    "PnmSource": PnmSource,
    "PrecomputedStore": PrecomputedStore,
    "QptiffSource": QptiffSource,
    "SafeSource": SafeSource,
    "SafeStore": SafeStore,
    "SafetensorsSource": SafetensorsSource,
    "SafetensorsStore": SafetensorsStore,
    "TiffSource": TiffSource,
    "VsiSource": VsiSource,
    "Zarr2Store": Zarr2Store,
    "Zarr3Source": Zarr3Source,
    "Zarr3Store": Zarr3Store,
}

__all__ = [
    "CziSource",
    "DicomSource",
    "EnviSource",
    "FitsSource",
    "FlacSource",
    "GribSource",
    "H5jSource",
    "Hdf4Source",
    "Hdf5Source",
    "ImsSource",
    "LifSource",
    "Mp3Source",
    "Mp4Source",
    "MrcSource",
    "N5Store",
    "Nd2Source",
    "NdpiSource",
    "Netcdf3Source",
    "NiftiSource",
    "NpySource",
    "NrrdSource",
    "OmeZarrStore",
    "PnmSource",
    "PrecomputedStore",
    "QptiffSource",
    "SafeSource",
    "SafeStore",
    "SafetensorsSource",
    "SafetensorsStore",
    "TiffSource",
    "VsiSource",
    "Zarr2Store",
    "Zarr3Source",
    "Zarr3Store",
]
