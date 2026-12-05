"""refkv's drop-in for VirtualiZarr 2.8.0's `HDFParser` (`virtualizarr/parsers/hdf/hdf.py`):
`refkv.experimental_virtualizarr.HDFParser`, found there by discovery. It needs the
`virtualizarr` extra, as that module does."""

from __future__ import annotations

from collections.abc import Callable, Iterable
from typing import TYPE_CHECKING, Any

from refkv._extras import missing

try:
    from obspec_utils.readers import BlockStoreReader
except ImportError as e:
    raise missing("virtualizarr", "refkv's drop-in HDFParser (refkv.experimental_virtualizarr)", e) from e

if TYPE_CHECKING:
    from obspec_utils.registry import ObjectStoreRegistry
    from virtualizarr.manifests import ManifestStore

__all__ = ["HDFParser"]


class HDFParser:
    """A VirtualiZarr parser of HDF5 and netCDF-4 files, with the signature of VirtualiZarr's
    `HDFParser`, that zarrifies the file with refkv and presents it with the layout
    `refkv.experimental-virtualizarr` (whose HDF5 writer's docstring,
    `refkv.formats.hdf5.virtualizarr`, lists where the two presentations differ).

    - `group`: the group of the file to use as the ManifestStore's root, its path with `/` between
      names, with or without a leading `/`, a name `.` meaning the group it is in; None for the root.
    - `drop_variables`: the names of the datasets and groups of that group to leave out; a dataset
      or group of the same name below it is kept, as in `HDFParser`.
    - `reader_factory`: taken, and not used: refkv reads the file with its own reader, through the
      store the registry gives for its URL.
    - `links_and_references`: not taken yet (NotImplementedError when true): refkv presents a
      dataset of object references by its own `_REFERENCE` convention.

    A file refkv does not read as HDF5 is rejected (`refkv.errors.Rejected`): a file of another
    format, which `HDFParser` fails on, and an HDF5 file refkv reads as another profile by its content
    (a profile whose `chosen_by` is `hdf5`), which `HDFParser` reads as any HDF5 file. So is a file
    the layout refuses (`refkv.layouts.LayoutRejected`), for any of its nodes: the whole file is
    presented before `group` and `drop_variables` choose from it.
    """

    def __init__(
        self,
        group: str | None = None,
        drop_variables: Iterable[str] | None = None,
        reader_factory: Callable[..., Any] = BlockStoreReader,
        links_and_references: bool = False,
    ) -> None:
        if links_and_references:
            raise NotImplementedError(
                "refkv's HDFParser does not take links_and_references=True yet "
                "(https://github.com/d-v-b/refkv/issues/271)")
        self.group = group
        self.drop_variables = drop_variables
        self.reader_factory = reader_factory
        self.links_and_references = links_and_references

    def __call__(self, url: str, registry: ObjectStoreRegistry[Any]) -> ManifestStore:
        """The ManifestStore of the HDF5 or netCDF-4 file at `url`, read through `registry`."""
        # a format's package imports refkv.build and refkv.zarrify, which find it by discovery, only when called
        from refkv.experimental_virtualizarr import _present  # noqa: PLC0415

        group = "/".join(name for name in (self.group or "").split("/") if name not in ("", ".")) or None
        return _present(url, registry, "hdf5", group=group, drop=self.drop_variables or ())
