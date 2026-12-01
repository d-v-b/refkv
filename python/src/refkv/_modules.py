"""The modules of a package, found by discovery: how a package of one module per format (the
routines of `refkv.routines`, the writers of a layout) finds its formats without a list of
them, and how shared code reaches a format's own code in `refkv.formats` without naming it."""

from __future__ import annotations

import functools
import importlib
import importlib.util
import pkgutil
from collections.abc import Callable, Iterable
from types import ModuleType
from typing import Any

import refkv.formats
from refkv.profiles import REGISTRY

__all__ = ["format_hooks", "format_module", "format_modules", "profile_modules", "submodules"]


def submodules(package: str, path: Iterable[str]) -> dict[str, ModuleType]:
    """The modules of `package` (its `__name__`, at its `__path__`), imported, by name in ascending
    order, but those whose name starts with `_`, which hold what the others share."""
    return {info.name: importlib.import_module(f"{package}.{info.name}")
            for info in sorted(pkgutil.iter_modules(path), key=lambda info: info.name)
            if not info.name.startswith("_")}


@functools.cache
def format_modules(name: str) -> tuple[ModuleType, ...]:
    """The module `name` (such as `hooks` or `store_form`) of each format's package under
    `refkv.formats` that has one, imported, in the order of the packages' names. Only that module
    is imported, and its package's `__init__`, which is empty."""
    found = []
    for info in sorted(pkgutil.iter_modules(refkv.formats.__path__), key=lambda info: info.name):
        module = f"{refkv.formats.__name__}.{info.name}.{name}"
        if info.ispkg and importlib.util.find_spec(module) is not None:
            found.append(importlib.import_module(module))
    return tuple(found)


def format_module(profile: str, name: str) -> ModuleType | None:
    """The module `name` of the package of the format `profile` (`refkv.formats.<m>`, `<m>` its name
    with `-` as `_`), imported, or None where the format has no such module (or no package, or a
    name no module can have, such as a profile class's own)."""
    module = profile.replace("-", "_")
    if not module.isidentifier():
        return None
    package = f"{refkv.formats.__name__}.{module}"
    try:
        spec = importlib.util.find_spec(f"{package}.{name}")
    except ModuleNotFoundError as e:
        if e.name != package:
            raise
        return None
    return None if spec is None else importlib.import_module(f"{package}.{name}")


@functools.cache
def profile_modules(name: str) -> dict[str, ModuleType]:
    """The module `name` (such as `virtualizarr`) of each format's package that has one
    (`format_module`), imported, by the name of its profile in the registry, in ascending order: how
    shared code that keys a format's code by its profile (a layout's writers) finds it."""
    found = {}
    for profile in sorted(str(e["name"]) for e in REGISTRY):
        if (module := format_module(profile, name)) is not None:
            found[profile] = module
    return found


def format_hooks(name: str) -> list[Callable[..., Any]]:
    """The function `name` of each format's `hooks` module that has one (`format_modules`), in
    the order of the formats' packages: a step of shared code a format takes part in, such as
    `store_profile` (a store's profile, from its keys, where the core's rule finds none)."""
    return [hook for module in format_modules("hooks") if callable(hook := getattr(module, name, None))]
