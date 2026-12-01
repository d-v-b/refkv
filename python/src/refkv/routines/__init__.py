"""Routines of a format's convention that a layout may share with refkv's own projection, each the
binding of the function that projection calls (the design of d-v-b/refkv#278, "The routines").

A format's routines are its package's `routines` module (`refkv.formats.<m>.routines`, `<m>` its
name with `-` as `_`), and those of a convention several formats share a module of this package
named for it; each lists them in its `__all__`, and its docstring says what they make. A module of
this package whose name starts with `_` holds what the others share, and exports nothing; `coding`
holds the coding routines formats share, and `call`, the core's coding routine each format's call. A
format's routines import what they share from those modules, never from this package's names.

The package exports every such module's names, found by discovery the first time one of its names
(or its `__all__`) is asked for, not when it is imported: a format's routines import the modules
this package shares, which imports the package first, and finding the routines then would import
the format's module before it is defined. A format adds or changes its routines in its own module
alone."""

from __future__ import annotations

import functools
from collections.abc import Iterable
from types import ModuleType
from typing import Any

from refkv._modules import format_modules, submodules


def _discover(modules: Iterable[ModuleType]) -> dict[str, Any]:
    """Every name `modules` export, by name. ImportError where two modules export one name."""
    found: dict[str, Any] = {}
    for module in modules:
        for name in module.__all__:
            if name in found:
                raise ImportError(f"routine modules export {name} twice, the second time from {module.__name__}")
            found[name] = getattr(module, name)
    return found


@functools.cache
def _exported() -> dict[str, Any]:
    """Every name the routine modules export: this package's (but those whose name starts with `_`),
    then each format's, in the order of their names."""
    return _discover([*submodules(__name__, __path__).values(), *format_modules("routines")])


def __getattr__(name: str) -> Any:  # noqa: ANN401 (a routine or its class, of any format)
    """A routine, or its class, by name; `__all__`, the names of them all, sorted."""
    exported = _exported()
    if name == "__all__":
        return sorted(exported)
    if name in exported:
        return exported[name]
    if name in globals():  # a module of this package, which finding the routines imported
        return globals()[name]
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


def __dir__() -> list[str]:
    exported = _exported()  # first, as it imports this package's modules
    return sorted({*globals(), *exported})
