"""The layouts a hierarchy holds (spec/zarrify.md §1.7
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>): `Image`
and `Dataset`, as a call names them (`refkv.zarrify` gives them), and `layout_names`, the names
the Rust core's projection takes for them."""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass

from refkv._narrow import string
from refkv.profiles import REGISTRY

__all__ = ["DATASET_LAYOUTS", "Dataset", "Image", "layout_names"]


@dataclass(frozen=True)
class Image:
    """The format's image layout: its convention's hierarchy, the root of every output."""


@dataclass(frozen=True)
class Dataset:
    """The format's dataset layout (conventions §9
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>), beside the
    image in the same hierarchy, referencing the same bytes: for a format with a dataset
    convention, `<format>-dataset` in the registry (MRC's, `mrc-dataset`)."""


# the profiles with a dataset layout: those whose `<name>-dataset` is a layout of the registry
DATASET_LAYOUTS = frozenset(string(e["name"]).removesuffix("-dataset") for e in REGISTRY if e["kind"] == "layout")


def layout_names(layouts: Iterable[object] | None, fmt: str) -> list[str] | None:
    """The layouts the projection of `fmt` writes beside the image, as the Rust core names
    them, for `layouts` (None: every one the format has)."""
    if layouts is None:
        return None
    layouts = list(layouts)
    if not any(isinstance(layout, Image) for layout in layouts):
        raise ValueError("layouts must hold Image(): the image layout is the hierarchy's root")
    for layout in layouts:
        if not isinstance(layout, (Image, Dataset)):
            raise TypeError(f"a layout is Image() or Dataset(), not {layout!r}")
    if any(isinstance(layout, Dataset) for layout in layouts):
        if fmt not in DATASET_LAYOUTS:
            have = ", ".join(sorted(DATASET_LAYOUTS)) or "none"
            raise ValueError(f"{fmt} has no dataset layout (the formats with one: {have})")
        return ["dataset"]
    return []
