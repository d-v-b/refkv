"""The package's layers, read from its sources with `ast` (no module is imported):

- no import cycle runs through the package's modules;
- a format's package (`refkv.formats.<m>`) imports no other format's, nor `refkv.zarrify` or
  `refkv.build`, which find its code by discovery, directly or through the modules it imports;
- a stage of `refkv.pipeline` imports neither `refkv.zarrify` nor `refkv.build`, which run it,
  directly or through the modules it imports.

An import counts where it runs when its module is imported: at module level (in a class body, a
`try` or an `if` too), not in a function's body, which runs when called (a deliberate lazy
import), nor under `if TYPE_CHECKING:`, which never runs. It imports the module it names: `import
a.b` and `from a import b` name `a.b` when that is a module of the package, and `from a import
name` names `a` otherwise (`from refkv import _core` is `refkv._core`; `from refkv import Range`
is the package `refkv`). Importing a module runs the `__init__` of each package above it first, so
those packages count as imported too, but those above the importing module itself, whose import
is already under way.
"""

import ast
import shutil
from collections.abc import Iterator
from pathlib import Path

import paths

SRC = paths.PACKAGE

PENDING = {("refkv.build.plugin", "refkv.zarrify")}
"""The imports of a cycle that are still to go, each (importer, imported), left out of the cycle
check while they are in the package: `refkv.build.plugin` imports `refkv.zarrify.layouts`, and so
runs `refkv.zarrify`'s `__init__`, which gives a plugin layout its input through `refkv.build`
(d-v-b/refkv#459 moves the layouts out of `refkv.zarrify`)."""

STAGES_ABOVE = ("refkv.zarrify", "refkv.build")
"""The packages a format's code and a stage of `refkv.pipeline` do not import."""


def modules(src: Path) -> dict[str, Path]:
    """The modules of the package at `src` (a `.py` file, or a stub with no source beside it, as
    the Rust core's `_core.pyi`), by name."""
    found: dict[str, Path] = {}
    for path in sorted(src.rglob("*.py*")):
        if path.suffix not in (".py", ".pyi") or "__pycache__" in path.parts:
            continue
        parts = path.relative_to(src.parent).with_suffix("").parts
        name = ".".join(parts[:-1] if parts[-1] == "__init__" else parts)
        found.setdefault(name, path)
    return found


def _run_on_import(tree: ast.Module) -> Iterator[ast.Import | ast.ImportFrom]:
    """The imports of `tree` that run when it is imported."""
    def walk(nodes: list[ast.stmt]) -> Iterator[ast.Import | ast.ImportFrom]:
        for node in nodes:
            if isinstance(node, (ast.Import, ast.ImportFrom)):
                yield node
            elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                continue
            elif isinstance(node, ast.If) and ast.unparse(node.test) in ("TYPE_CHECKING", "typing.TYPE_CHECKING"):
                yield from walk(node.orelse)
            else:
                for field in ("body", "orelse", "finalbody", "handlers", "cases"):
                    for child in getattr(node, field, []):
                        yield from walk(child.body if isinstance(child, (ast.ExceptHandler, ast.match_case))
                                        else [child])
    return walk(tree.body)


def _above(name: str) -> list[str]:
    """The packages above the module `name`, outermost first."""
    parts = name.split(".")
    return [".".join(parts[:i]) for i in range(1, len(parts))]


def graph(src: Path) -> dict[str, set[str]]:
    """Each module of the package at `src`, and the modules of the package its import imports."""
    found = modules(src)
    edges: dict[str, set[str]] = {}
    for name, path in found.items():
        package = name if path.stem == "__init__" else name.rpartition(".")[0]
        named: list[str] = []
        for node in _run_on_import(ast.parse(path.read_text(encoding="utf-8"))):
            if isinstance(node, ast.Import):
                named += [a.name for a in node.names]
                continue
            base = node.module or ""
            if node.level:
                parts = package.split(".")
                base = ".".join(parts[:len(parts) - node.level + 1] + ([base] if base else []))
            named += [f"{base}.{a.name}" if f"{base}.{a.name}" in found else base for a in node.names]
        imported = set()
        for module in named:
            if module in found:
                imported.add(module)
                imported |= {p for p in _above(module) if p not in _above(name)}
        imported.discard(name)
        edges[name] = imported
    return edges


def cycles(edges: dict[str, set[str]]) -> list[list[str]]:
    """The cycles of `edges`: each set of two or more modules that import one another, through
    the others, sorted (Tarjan's strongly connected components)."""
    index: dict[str, int] = {}
    low: dict[str, int] = {}
    stack: list[str] = []
    found: list[list[str]] = []

    def visit(v: str) -> None:
        index[v] = low[v] = len(index)
        stack.append(v)
        for w in sorted(edges.get(v, ())):
            if w not in index:
                visit(w)
                low[v] = min(low[v], low[w])
            elif w in stack:
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            component = []
            while (w := stack.pop()) != v:
                component.append(w)
            if component:
                found.append(sorted([v, *component]))

    for v in sorted(edges):
        if v not in index:
            visit(v)
    return sorted(found)


def reached(edges: dict[str, set[str]], name: str) -> set[str]:
    """The modules importing `name` imports, directly or through the others."""
    seen: set[str] = set()
    todo = [name]
    while todo:
        for m in edges.get(todo.pop(), set()) - seen:
            seen.add(m)
            todo.append(m)
    seen.discard(name)
    return seen


def breaches(edges: dict[str, set[str]]) -> dict[str, list[str]]:
    """The imports that cross a layer the wrong way, by importer, each a module it imports directly
    or through others: a format's of another format or of `STAGES_ABOVE`, and a pipeline stage's of
    `STAGES_ABOVE`."""
    def within(module: str, package: str) -> bool:
        return module == package or module.startswith(package + ".")

    found = {}
    for name in sorted(edges):
        imported = reached(edges, name)
        if within(name, "refkv.formats") and name != "refkv.formats":
            own = ".".join(name.split(".")[:3])
            wrong = [m for m in imported if any(within(m, p) for p in STAGES_ABOVE)
                     or (within(m, "refkv.formats") and m != "refkv.formats" and not within(m, own))]
        elif within(name, "refkv.pipeline"):
            wrong = [m for m in imported if any(within(m, p) for p in STAGES_ABOVE)]
        else:
            continue
        if wrong:
            found[name] = sorted(wrong)
    return found


def test_imports_are_resolved(tmp_path):
    """An import names a module of the package, the packages above it that the importer is not
    in included; only those that run on import count."""
    files = {
        "__init__.py": "from pkg.a import x\n",
        "_core.pyi": "",
        "a.py": "import os\nfrom pkg import _core\nfrom pkg import Thing\n",
        "b/__init__.py": "from . import c\nfrom .c import y\n",
        "b/c.py": ("from __future__ import annotations\nfrom typing import TYPE_CHECKING\nfrom .. import a\n"
                   "if TYPE_CHECKING:\n    import pkg.d\nelse:\n    import pkg.e.f\n"
                   "def g():\n    import pkg.d\n"
                   "try:\n    from pkg.b import c\nexcept ImportError:\n    import pkg.d as d\n"),
        "d.py": "",
        "e/__init__.py": "",
        "e/f.py": "from pkg.b.c import y\n",
    }
    for rel, text in files.items():
        (tmp_path / "pkg" / rel).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / "pkg" / rel).write_text(text)
    assert graph(tmp_path / "pkg") == {
        "pkg": {"pkg.a"},
        "pkg._core": set(),
        "pkg.a": {"pkg", "pkg._core"},
        "pkg.b": {"pkg.b.c"},
        "pkg.b.c": {"pkg.a", "pkg.e", "pkg.e.f", "pkg.d"},
        "pkg.d": set(),
        "pkg.e": set(),
        "pkg.e.f": {"pkg.b", "pkg.b.c"},
    }
    assert cycles(graph(tmp_path / "pkg")) == [["pkg", "pkg.a"], ["pkg.b", "pkg.b.c", "pkg.e.f"]]


def test_the_package_has_no_import_cycle():
    edges = graph(SRC)
    stale = sorted(edge for edge in PENDING if edge[1] not in edges.get(edge[0], set()))
    assert stale == [], f"imports PENDING names that the package no longer has: {stale}"
    for importer, imported in PENDING:
        edges[importer] = edges[importer] - {imported}
    assert cycles(edges) == []


def test_no_layer_imports_one_above_it():
    assert breaches(graph(SRC)) == {}


def test_a_format_package_s_init_is_empty():
    """A format's `__init__` holds no code (a docstring at most), so that finding its modules
    imports nothing optional."""
    held = [path.relative_to(SRC).as_posix() for path in sorted((SRC / "formats").glob("*/__init__.py"))
            if [n for n in ast.parse(path.read_text(encoding="utf-8")).body
                if not (isinstance(n, ast.Expr) and isinstance(n.value, ast.Constant))]]
    assert held == []


def _copy(tmp_path: Path) -> Path:
    pkg = tmp_path / "refkv"
    shutil.copytree(SRC, pkg, ignore=shutil.ignore_patterns("__pycache__", "*.so", "*.pyd"))
    return pkg


def _plant(path: Path, line: str) -> None:
    path.write_text(line + "\n" + path.read_text(encoding="utf-8"), encoding="utf-8")


def test_a_planted_cycle_is_found(tmp_path):
    """`refkv.build.parsed` importing `refkv.zarrify` again, which runs `refkv.build.parsed`'s
    `read` for a plugin layout, is a cycle."""
    pkg = _copy(tmp_path)
    _plant(pkg / "build" / "parsed.py", "import refkv.zarrify")
    edges = graph(pkg)
    for importer, imported in PENDING:
        edges[importer] = edges[importer] - {imported}
    assert any({"refkv.build.parsed", "refkv.zarrify"} <= set(c) for c in cycles(edges)), cycles(edges)


def test_planted_breaches_are_found(tmp_path):
    """A format's module importing another format's, or a module of `refkv.zarrify` (through a
    relative import, too), and a pipeline stage importing `refkv.build`."""
    pkg = _copy(tmp_path)
    _plant(pkg / "formats" / "dicom" / "hooks.py", "from refkv.formats.ome_zarr import hooks")
    _plant(pkg / "formats" / "ome_zarr" / "hooks.py", "from ...zarrify import sources")
    _plant(pkg / "pipeline" / "parse.py", "from refkv.build import read")
    found = breaches(graph(pkg))
    assert set(found) == {"refkv.formats.dicom.hooks", "refkv.formats.ome_zarr.hooks", "refkv.pipeline.parse"}
    # each of the formats' hooks reaches refkv.zarrify, the dicom one through the ome_zarr one
    assert {"refkv.formats.ome_zarr", "refkv.formats.ome_zarr.hooks", "refkv.zarrify",
            "refkv.zarrify.sources"} <= set(found["refkv.formats.dicom.hooks"])
    assert {"refkv.zarrify", "refkv.zarrify.sources"} <= set(found["refkv.formats.ome_zarr.hooks"])
    assert {"refkv.build", "refkv.build.parsed"} <= set(found["refkv.pipeline.parse"])
