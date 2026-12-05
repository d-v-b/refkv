"""refkv's drop-in for VirtualiZarr 2.8.0's `ENVIParser` (`virtualizarr/parsers/envi.py`):
`refkv.experimental_virtualizarr.ENVIParser`, found there by discovery. It needs the
`virtualizarr` extra, as that module does."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from refkv.errors import Rejected
from refkv.formats.envi.hooks import virtualizarr_input
from refkv.host.beside import scope_keys

if TYPE_CHECKING:
    from obspec_utils.registry import ObjectStoreRegistry
    from virtualizarr.manifests import ManifestStore

__all__ = ["ENVIParser"]


class ENVIParser:
    """A VirtualiZarr parser of ENVI rasters, with the signature of VirtualiZarr's `ENVIParser`,
    that zarrifies the raster with refkv and presents it with the layout
    `refkv.experimental-virtualizarr` (whose ENVI writer's docstring, `refkv.formats.envi.virtualizarr`,
    lists where the two presentations differ). As for `ENVIParser`, the raster is named by its data
    file.

    - `header_url`: the URL of the `.hdr` header; None for the header beside the data file that
      `ENVIParser` finds, the data file's name with `.hdr` added, else with its extension replaced.
      refkv reads a raster from its header, and finds the data file beside it by its own rules
      (formats/envi/spec.md §8.3 <https://github.com/d-v-b/refkv/blob/main/formats/envi/spec.md#83-the-data-file>),
      so a header that is not in the data file's directory, or whose name those rules do not lead
      from to the data file (`meta.hdr` for `scene.dat`), is rejected (`refkv.errors.Rejected`).
    - `split_chunks_along_outer_axis`: true for a chunk per index of the outermost axis of the file,
      false for the whole array as one chunk; a gzip file has one chunk either way. Any value is
      read as true or false, as `ENVIParser` reads it.

    A raster whose header is not found, which `ENVIParser` fails on, is rejected, as is one the
    layout refuses (`refkv.layouts.LayoutRejected`).
    """

    def __init__(
        self,
        header_url: str | None = None,
        split_chunks_along_outer_axis: bool = True,
    ) -> None:
        self.header_url = header_url
        self.split_chunks_along_outer_axis = split_chunks_along_outer_axis

    def __call__(self, url: str, registry: ObjectStoreRegistry[Any]) -> ManifestStore:
        """The ManifestStore of the ENVI raster whose data file is at `url`, read through `registry`."""
        # a format's package imports refkv.build and refkv.zarrify, which find it by discovery, only when called
        from refkv.experimental_virtualizarr import _present  # noqa: PLC0415

        header = self.header_url or virtualizarr_input(url, registry)
        if header is None:
            raise Rejected(f"{url}: no ENVI header beside it, named as ENVIParser looks for one")
        # the scope's own rule, so that this check and the read's agree on every spelling of a URL; and
        # the data file one key beside the header, which is all the profile's rules look for (envi.md §8.3
        # <https://github.com/d-v-b/refkv/blob/main/formats/envi/spec.md#83-the-data-file>)
        beside = f"{header}: refkv finds an ENVI raster's data file beside its header, and the data file {url}"
        try:
            keys = scope_keys(header, url)
        except ValueError as e:
            raise Rejected(f"{beside} is not a file in this header's directory: {e}") from None
        if keys is None:
            raise Rejected(f"{beside} names the header's directory, not a file in it")
        if len(keys) != 1 or "/" in keys[0]:
            raise Rejected(f"{beside} is not a file in this header's directory, but {keys}")
        # the data file at url is the one read beside the header: the profile probes others, and
        # the scope keeps it from opening them
        options = {"split_chunks_along_outer_axis": bool(self.split_chunks_along_outer_axis)}
        return _present(header, registry, "envi", options=options, scope=url)

