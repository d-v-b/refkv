"""The ENVI profile's hooks into shared code (`refkv._modules.format_hooks`)."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from obspec_utils.registry import ObjectStoreRegistry

__all__ = ["virtualizarr_input"]


def virtualizarr_input(url: str, registry: ObjectStoreRegistry[Any]) -> str | None:
    """The URL of the ENVI header beside the data file at `url`, as VirtualiZarr's `ENVIParser` finds
    it, for `refkv.experimental_virtualizarr.RefkvParser` to zarrify where no profile accepts the input at `url`:
    VirtualiZarr names an ENVI raster by its data file, refkv by its `.hdr` header. It is `url`
    with `.hdr` added, else with its suffix replaced by `.hdr`; None where neither can be read
    (a probe that fails for any reason, such as S3's 403 for a missing key without list rights,
    is no header, as for `ENVIParser`) or the registry holds no store for `url`."""
    head, _, name = url.rpartition("/")
    stem = name.rpartition(".")[0]
    candidates = [f"{url}.hdr"] + ([f"{head}/{stem}.hdr"] if stem else [])
    for candidate in candidates:
        try:
            store, path = registry.resolve(candidate)
        except ValueError:
            return None
        try:
            store.head(path)
        except Exception:  # noqa: BLE001, S112 (any failed probe is no header; the caller's Rejected stands)
            continue
        return candidate
    return None
