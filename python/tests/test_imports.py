"""What refkv imports.

- refkv does not import xarray: it calls the methods of the datasets it is given,
  and xarray is a dependency only of the documentation's examples and the tests.
- refkv does not import obstore, which the base install does not have: the
  application's stores come in through `registry=`.
- Only the zarr adapter (`refkv.zarr`, its data types and codecs) and the VirtualiZarr conversions
  (`refkv.convert`, `refkv.shards`, `refkv.virtualizarr`) import zarr, which the base install does not
  have: the other modules neither import it nor import the adapter.
- `import refkv` imports none of the ZIP binding's code but the names it reserves
  (`refkv.vzip.names`): its reader and writer are imported when a store is opened or
  saved."""

import ast
import importlib
import shutil
import subprocess
import sys
from collections.abc import Collection
from pathlib import Path

import paths
import pytest

sys.path.insert(0, str(paths.SPEC_TOOLS))
import profiles

SRC = paths.PACKAGE

ZARR_MODULES = ({p.relative_to(SRC).as_posix() for p in (SRC / "zarr").rglob("*.py")}
                | {path.relative_to(SRC).as_posix() for _, path, _ in profiles.definitions("zarr.codecs")}
                | {"convert.py", "shards.py", "virtualizarr.py"})
"""The modules that may import zarr, relative to the package: the adapter, `refkv.zarr` and its
submodules (its data types among them), whose import imports it; each module that registers a
codec, wherever it is, as spec/tools/profiles.py finds them for their entry points; and the
VirtualiZarr conversions."""


def imports_of(module: str, source: str) -> list[int]:
    """The line numbers of the imports of `module` (or a submodule) in `source`, at
    module level or in a function, other than those under `if TYPE_CHECKING:`,
    which never run."""
    tree = ast.parse(source)
    skipped = {
        id(node)
        for block in ast.walk(tree)
        if isinstance(block, ast.If) and ast.unparse(block.test) in ("TYPE_CHECKING", "typing.TYPE_CHECKING")
        for stmt in block.body
        for node in ast.walk(stmt)
    }
    lines = []
    for node in ast.walk(tree):
        if id(node) in skipped:
            continue
        if isinstance(node, ast.Import):
            names = [a.name for a in node.names]
        elif isinstance(node, ast.ImportFrom) and node.level == 0:
            names = [node.module or ""]
            if node.module == module.rpartition(".")[0]:  # from refkv import zarr
                names += [f"{node.module}.{a.name}" for a in node.names]
        else:
            continue
        if any(n == module or n.startswith(module + ".") for n in names):
            lines.append(node.lineno)
    return lines


def importers(src: Path, module: str, allowed: Collection[str] = frozenset()) -> dict[str, list[int]]:
    """The modules of the package at `src`, other than `allowed`, that import
    `module`, with the lines that do."""
    return {
        rel: lines
        for path in sorted(src.rglob("*.py"))
        if (rel := path.relative_to(src).as_posix()) not in allowed
        and (lines := imports_of(module, path.read_text()))
    }


def zarr_importers(src: Path) -> dict[str, list[int]]:
    """The modules outside `ZARR_MODULES` that import zarr or the adapter."""
    found = importers(src, "zarr", ZARR_MODULES)
    for rel, lines in importers(src, "refkv.zarr", ZARR_MODULES).items():
        found[rel] = sorted(set(found.get(rel, [])) | set(lines))
    return found


def test_imports_are_found():
    cases = {
        "import xarray as xr\n": [1],
        "import os, xarray\n": [1],
        "from xarray import Dataset\n": [1],
        "from xarray.core import dataset\n": [1],
        "import xarray.testing\n": [1],
        "def f():\n    import xarray as xr\n": [2],
        "try:\n    import xarray\nexcept ImportError:\n    pass\n": [2],
        "if TYPE_CHECKING:\n    import xarray as xr\nelse:\n    import xarray\n": [4],
        "if typing.TYPE_CHECKING:\n    from xarray import Dataset\n": [],
        "import xarray_extras\nfrom . import xarray\nx = 'import xarray'\n": [],
    }
    assert {src: imports_of("xarray", src) for src in cases} == cases
    adapter = {
        "import refkv.zarr\n": [1],
        "from refkv.zarr import store\n": [1],
        "from refkv import zarr\n": [1],
        "from refkv import store, zarr\n": [1],
        "from refkv import store\nimport refkv.zarrish\n": [],
    }
    assert {src: imports_of("refkv.zarr", src) for src in adapter} == adapter


def test_refkv_does_not_import_xarray():
    found = importers(SRC, "xarray")
    assert found == {}, f"modules of refkv import xarray (file: lines): {found}"


def test_refkv_does_not_import_obstore():
    """obstore is an extra (refkv[obstore]): an application passes its stores as
    `registry=`, and refkv reads local files and http(s) URLs itself."""
    found = importers(SRC, "obstore")
    assert found == {}, f"modules of refkv import obstore (file: lines): {found}"


def test_only_the_adapter_imports_zarr():
    found = zarr_importers(SRC)
    assert found == {}, (f"modules of refkv outside {sorted(ZARR_MODULES)} import zarr or "
                         f"refkv.zarr (file: lines): {found}")


def test_the_zarr_guard_finds_a_planted_import(tmp_path):
    """The guard, on a copy of the package with imports of zarr planted in a core
    module (in a function), in a new module, and of the adapter in the CLI."""
    pkg = tmp_path / "refkv"
    shutil.copytree(SRC, pkg, ignore=shutil.ignore_patterns("__pycache__"))
    assert zarr_importers(pkg) == {}
    reader = pkg / "reader.py"
    n = reader.read_text().count("\n")
    reader.write_text(reader.read_text() + "\n\ndef planted():\n    from zarr.abc.store import Store\n")
    (pkg / "zarrify" / "planted.py").write_text("import zarr.storage\n")
    cli = pkg / "vzip" / "cli.py"
    cli.write_text("import refkv.zarr\n" + cli.read_text())
    assert zarr_importers(pkg) == {"vzip/cli.py": [1], "reader.py": [n + 4], "zarrify/planted.py": [1]}


def test_importing_the_core_imports_no_zarr():
    """Every module but the zarr ones, imported in a fresh interpreter, leaves zarr
    unimported."""
    names = sorted(
        ".".join(("refkv", *path.relative_to(SRC).with_suffix("").parts)).removesuffix(".__init__")
        for path in SRC.rglob("*.py")
        if path.relative_to(SRC).as_posix() not in ZARR_MODULES and path.name != "__main__.py")
    code = f"""
import importlib, sys
for name in {names!r}:
    importlib.import_module(name)
loaded = sorted(n for n in sys.modules if n in ("zarr", "refkv.zarr") or n.startswith(("zarr.", "refkv.zarr.")))
print(len([n for n in sys.modules if n.startswith("refkv.")]), loaded)
"""
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True)
    count, loaded = out.stdout.split(" ", 1)
    assert int(count) > 15, out.stdout
    assert loaded.strip() == "[]", out.stdout


def test_importing_refkv_imports_no_zip_code():
    """`import refkv` leaves the ZIP binding's reader and writer unimported: a
    ReferenceStore needs only the names the binding reserves (refkv.vzip.names)."""
    code = "import sys, refkv\nprint(sorted(n for n in sys.modules if n.startswith('refkv.vzip')))"
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True)
    assert out.stdout.strip() == "['refkv.vzip', 'refkv.vzip.names']", out.stdout


@pytest.mark.parametrize("first", ["refkv.ir", "refkv.ir.store", "refkv.zarrify", "refkv.zarrify.common",
                                   "refkv.zarrify.layouts", "refkv.build", "refkv.build.parsed",
                                   "refkv.build.seal", "refkv.build.plugin", "refkv.zarrify.layouts.examples.bare"])
def test_each_side_of_the_zarrify_and_build_cycle_imports_first(first):
    """refkv.zarrify gives a plugin layout its input through refkv.build, whose refkv.build.plugin
    imports refkv.zarrify.layouts and so runs refkv.zarrify's `__init__` (the cycle
    test_layering.py's PENDING leaves out): each of them can be the first module of them a process
    imports. It goes with that import."""
    code = f"import {first}, refkv.ir, refkv.zarrify, refkv.build; print(refkv.build.apply.__name__)"
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=False)
    assert (out.returncode, out.stdout.strip()) == (0, "apply"), out.stderr


@pytest.mark.parametrize("module", ["refkv.errors", "refkv.profiles", "refkv.entries", "refkv.ir", "refkv.ir.output",
                                    "refkv.ir.stored", "refkv.ir.store", "refkv.host", "refkv.host.planner",
                                    "refkv.host.beside", "refkv.host.inputs", "refkv.host.runs",
                                    "refkv.pipeline.parse"])
def test_the_layers_below_zarrify_import_without_it(module):
    """The errors, the profile registry, the rules of an output's entries, the IR (refkv.ir), the
    host of the Rust core (refkv.host: its store readers, read planner and runs) and the parse stage
    (refkv.pipeline.parse) import nothing of refkv.zarrify or refkv.build, which build on them, when
    they are imported: test_layering.py reads the same of their sources."""
    code = (f"import sys, {module}; "
            "print(sorted(n for n in sys.modules if n.startswith(('refkv.zarrify', 'refkv.build'))))")
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True)
    assert out.stdout.strip() == "[]", out.stdout


@pytest.mark.parametrize(("old", "new"), [("refkv.zarrify.store", "refkv.host"),
                                          ("refkv.zarrify.profiles", "refkv.profiles")])
def test_a_moved_module_s_names_import_from_its_old_path(old, new):
    """A module that moved below refkv.zarrify (d-v-b/refkv#459) leaves its public names, those of
    its `__all__`, importable from where they were, as the same objects."""
    moved, kept = importlib.import_module(new), importlib.import_module(old)
    assert moved.__all__
    assert set(kept.__all__) == set(moved.__all__)
    assert all(getattr(kept, name) is getattr(moved, name) for name in moved.__all__)


def test_moved_names_import_from_their_old_modules():
    """The names refkv.zarrify.common and refkv.zarrify.layouts gave that moved below
    refkv.zarrify (d-v-b/refkv#459) are still theirs, as the same objects."""
    common, layouts = (importlib.import_module(f"refkv.zarrify.{m}") for m in ("common", "layouts"))
    moved = {"Rejected": "errors", "Output": "ir.output", "Part": "ir.output", "PAGE_SIZE": "ir.output",
             "reference_store": "ir.output", "reading_own_files": "ir.output", "MAX_PAYLOAD": "entries",
             "UA": "host.planner", "EtagLog": "host.planner", "STRONG_ETAG": "host.planner"}
    for name, home in moved.items():
        assert getattr(common, name) is getattr(importlib.import_module(f"refkv.{home}"), name), name
    entries = importlib.import_module("refkv.entries")
    for name in ("MAX_PAYLOAD", "SOURCE", "chunk_coords", "chunk_key", "dump"):
        assert getattr(layouts, name) is getattr(entries, name), name
