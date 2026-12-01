"""`refkv.routines`: each format's routines in a module of their own (its package's `routines`
module, or one of `refkv.routines` for a convention formats share), which `refkv.routines` and
`refkv.build` export by the names the modules export, found by discovery rather than listed."""

import importlib
import pkgutil
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import pytest

import refkv.build
import refkv.formats
from refkv.build import routines
from refkv.routines import _discover


def _routine_modules() -> list[ModuleType]:
    """The modules of `refkv.routines`, and each format's `routines` module, found here by a walk
    of the packages' directories, not by refkv's discovery."""
    found = [importlib.import_module(f"refkv.routines.{info.name}") for info in pkgutil.iter_modules(routines.__path__)]
    return found + [importlib.import_module(f"refkv.formats.{info.name}.routines")
                    for info in sorted(pkgutil.iter_modules(refkv.formats.__path__), key=lambda info: info.name)
                    if (Path(refkv.formats.__path__[0]) / info.name / "routines.py").is_file()]


def test_exports() -> None:
    """`refkv.build` and `refkv.routines` export each name of each routine module's
    `__all__`, as that module's object, and the shared modules export nothing."""
    exported: dict[str, object] = {}
    for module in _routine_modules():
        if module.__name__.rpartition(".")[2].startswith("_"):
            assert not getattr(module, "__all__", [])
            continue
        assert module.__all__
        exported.update({n: getattr(module, n) for n in module.__all__})
    assert sorted(exported) == routines.__all__
    assert set(exported) <= set(dir(routines))
    assert set(exported) <= set(refkv.build.__all__)
    assert set(exported) <= set(dir(refkv.build))
    for name, value in exported.items():
        assert getattr(routines, name) is value
        assert getattr(refkv.build, name) is value


def test_each_routine_module_imports_first() -> None:
    """Each routine module imports first, in a fresh interpreter, before anything has found the
    routines: a format's imports the modules `refkv.routines` shares, and so the package, which
    finds the routines only when one is asked for."""
    for module in _routine_modules():
        code = f"import {module.__name__}, refkv.routines; assert refkv.routines.__all__"
        subprocess.run([sys.executable, "-c", code], check=True)


def test_the_package_s_modules_are_its_attributes_at_first_access() -> None:
    """Each module of `refkv.routines` is its attribute, and in its `dir()`, the first time either
    is asked for in a fresh interpreter, as when the package imported them on its own import."""
    names = [info.name for info in pkgutil.iter_modules(routines.__path__)]
    for name in names:
        code = f"import refkv.routines as r; assert r.{name}.__name__ == 'refkv.routines.{name}'"
        subprocess.run([sys.executable, "-c", code], check=True)
    code = f"import refkv.routines as r; assert set({names!r}) <= set(dir(r))"
    subprocess.run([sys.executable, "-c", code], check=True)


def test_unknown_name() -> None:
    """`refkv.build` and `refkv.routines` have no name that neither they nor a routine module
    export."""
    with pytest.raises(AttributeError, match="no_such_routine"):
        _ = refkv.build.no_such_routine
    with pytest.raises(AttributeError, match="no_such_routine"):
        _ = routines.no_such_routine


def test_twice() -> None:
    """Two routine modules that export one name are an ImportError, not one silently hiding the
    other."""
    modules = []
    for name in ("a", "b"):
        module = ModuleType(f"twice_routines.{name}")
        module.__all__ = ["same"]  # type: ignore[attr-defined]
        module.same = 1  # type: ignore[attr-defined]
        modules.append(module)
    with pytest.raises(ImportError, match=r"export same twice, the second time from twice_routines\.b"):
        _discover(modules)
