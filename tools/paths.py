"""Where the repository keeps each kind of file: the one place a tool, script or test learns it.

A format's files are spread over several homes (the registry, the spec, the fixtures, the
conformance data, the Rust core). Each kind is named here once, as a template over the format's
name, so that moving a kind of file (#459's step 8 moves most of them to `formats/<p>/`) edits
this module and not the tools that read it. A file of one tool alone, such as a script's
neighbor, stays named where it is used.

In a template, `{p}` is the format's registry name (`ome-zarr`) and `{m}` its module name, the
name with `-` as `_` (`ome_zarr`). The fixtures and the output manifests are kept per fixture
directory, which is a format's name or a group of its inputs (`dicom_series`); their templates
take that directory as `{p}`.

From Python, put this directory on `sys.path` and `import paths`:

    paths.of("tiff").spec             # Path: <root>/spec/zarrify/tiff.md
    paths.fixture("tiff/bilevel.tif") # a fixture by its key, as manifests and tables name it
    paths.rel(path)                   # "spec/zarrify/tiff.md", relative to the root

JS, the justfile and the workflows read the same templates from `paths.json` beside this file,
which `just profiles` writes from `TEMPLATES` and `just sections` checks is current. A shell
can also ask: `python tools/paths.py <kind> <p>` prints one path, relative to the root.
"""

from __future__ import annotations

import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# --- shared locations -------------------------------------------------------------------------

FORMATS = ROOT / "formats"  # one directory per format: formats/<p>/
SPEC = ROOT / "spec"
SPEC_TOOLS = SPEC / "tools"
SPEC_HISTORY = SPEC / "history"  # records of past states
ZARRIFY = SPEC / "zarrify"  # the format documents
ZARRIFY_HUB = SPEC / "zarrify.md"  # the document that indexes them
CONVENTIONS_HUB = SPEC / "conventions.md"
CHANGES = ZARRIFY / "changes"  # changes/<p>/, and the hubs' changes/zarrify/ and changes/conventions/
SOURCE_METADATA = SPEC / "source_metadata"  # imported as the package `source_metadata`, with spec/ on sys.path
PROVENANCE = SPEC / "provenance"
DOCS = ROOT / "docs"
DOCS_SITE = ROOT / "docs-site"
DESIGN = ROOT / "design"
PROPOSALS = DESIGN / "proposals"
FIXTURES = ROOT / "fixtures"
GENERATORS = FIXTURES / "generators"
CONFORMANCE = ROOT / "conformance"
ZARRIFY_CONFORMANCE = CONFORMANCE / "zarrify"  # the comparison with the frozen reference
REFERENCE = ZARRIFY_CONFORMANCE / "reference"  # the frozen reference implementation
VZIP_CONFORMANCE = CONFORMANCE / "vzip"
IMPLS = CONFORMANCE / "impls"
MANIFESTS = CONFORMANCE / "outputs" / "manifests"
RUST = ROOT / "rust"
CORE = RUST / "refkv-core"  # the Rust core
CORE_FORMATS = CORE / "src" / "formats"
CLI = RUST / "refkv-cli"
CLI_TESTS = CLI / "tests"
BINDINGS = RUST / "refkv-python"  # the Python bindings' crate
TARGET = RUST / "target"
PYTHON = ROOT / "python"  # the refkv distribution
PYPROJECT = PYTHON / "pyproject.toml"
PYTHON_SRC = PYTHON / "src"
PACKAGE = PYTHON_SRC / "refkv"
PYTHON_TESTS = PYTHON / "tests"
JS = ROOT / "js"
JS_TESTS = JS / "test"
JS_CONFORMANCE = JS / "conformance"
DEMO = ROOT / "demo"
TOOLS = ROOT / "tools"
PATHS_JSON = TOOLS / "paths.json"

# --- each format's files ----------------------------------------------------------------------

TEMPLATES: dict[str, str] = {
    "profile": "formats/{p}/profile.json",  # its registry entry
    "spec": "spec/zarrify/{p}.md",  # its format document
    "spec_dir": "spec/zarrify/{p}",  # the document's files, and the format's data tables
    "stored_arrays": "spec/zarrify/{p}/stored-arrays.md",
    "description": "spec/zarrify/{p}/description.json",
    "schema": "spec/zarrify/{p}/schema.json",  # its source metadata's JSON Schema
    "source_metadata": "spec/source_metadata/{m}.py",  # what writes that schema
    "changes": "spec/zarrify/changes/{p}",
    "docs": "docs/zarrify/{p}",  # README.md, example.py
    "demo": "demo/examples/{p}.html",
    "fixtures": "fixtures/{p}",  # {p}: a fixture directory
    "generators": "fixtures/generators/{p}",  # write_*.py
    "corpus": "conformance/zarrify/corpus_{m}.txt",
    "rejects": "conformance/zarrify/rejects/{p}.json",
    "revised": "conformance/zarrify/revised/{p}.txt",
    "manifest": "conformance/outputs/manifests/{p}.jsonl",  # {p}: a fixture directory
    "core": "rust/refkv-core/src/formats/{m}",  # mod.rs, project.rs and the format's other modules
    "source_model": "rust/refkv-core/src/formats/{m}/schema.json",
    "core_tests": "rust/refkv-core/tests/{m}.rs",
    "binding": "rust/refkv-python/src/formats/{m}.rs",
    "js_tests": "js/test/{p}",
}


def module(p: str) -> str:
    """The module name of the format `p`: its name with `-` as `_`."""
    return p.replace("-", "_")


def template(kind: str, p: str) -> str:
    """The path of `kind` for the format `p`, relative to the root."""
    return TEMPLATES[kind].format(p=p, m=module(p))


@dataclass(frozen=True)
class Format:
    """The files of one format, each an absolute path (which need not exist); a member for each
    kind of `TEMPLATES`."""

    name: str
    profile: Path
    spec: Path
    spec_dir: Path
    stored_arrays: Path
    description: Path
    schema: Path
    source_metadata: Path
    changes: Path
    docs: Path
    demo: Path
    fixtures: Path
    generators: Path
    corpus: Path
    rejects: Path
    revised: Path
    manifest: Path
    core: Path
    source_model: Path
    core_tests: Path
    binding: Path
    js_tests: Path


def of(p: str) -> Format:
    """The files of the format `p`."""
    return Format(p, **{kind: ROOT / template(kind, p) for kind in TEMPLATES})


def names() -> list[str]:
    """Every format's name, from the registry's directories, sorted."""
    return sorted(d.parent.name for d in FORMATS.glob(f"*/{Path(TEMPLATES['profile']).name}"))


def _name(m: re.Match[str]) -> str:
    """The name a template's match gives: its `{p}`, or the format whose module its `{m}` is (or the
    module name itself, where no format's is)."""
    if (p := m.groupdict().get("p")) is not None:
        return p
    return {module(n): n for n in names()}.get(m.group("m"), m.group("m"))


def _pattern(kind: str, part: str) -> str:
    """A regex of the paths of `kind`, with `part` matching the template's name."""
    return re.escape(TEMPLATES[kind]).replace(r"\{p\}", f"(?P<p>{part})").replace(r"\{m\}", f"(?P<m>{part})")


def each(kind: str, root: Path = ROOT) -> dict[str, Path]:
    """Every file or directory of `kind` that exists under `root` (the repository's root by
    default), by the name its path gives, in the order of the paths: every match of the template,
    a format's or not (`each("fixtures")` includes `generators`; `fixture_dirs` leaves it out), so
    that a check over them also sees a stray one."""
    pattern = re.compile(_pattern(kind, "[^/]+"))
    found = {}
    for path in sorted(root.glob(template(kind, "*"))):
        if m := pattern.fullmatch(path.relative_to(root).as_posix()):
            found[_name(m)] = path
    return found


def fixture(key: str) -> Path:
    """The fixture `key`, `<directory>/<name>` as the manifests and test tables name one (a store's
    key may end in `/`)."""
    directory, _, rest = key.partition("/")
    return of(directory).fixtures / rest if rest else of(directory).fixtures


def fixture_key(path: Path) -> str:
    """The key of the fixture at `path`: the inverse of `fixture`, but that a store's key here has
    no trailing `/`."""
    for d in fixture_dirs():
        root = of(d).fixtures
        if path == root or root in path.parents:
            return f"{d}/{path.relative_to(root).as_posix()}".removesuffix("/.")
    raise ValueError(f"{path}: not under a fixture directory")


def fixture_dirs() -> list[str]:
    """Every fixture directory's name (a format's, or a group of its inputs'), sorted."""
    return sorted(d.name for d in FIXTURES.iterdir() if d.is_dir() and d != GENERATORS)


def owner(rel: str, kinds: tuple[str, ...] = tuple(TEMPLATES)) -> tuple[str, str] | None:
    """The (kind, name) of a format's file that the root-relative path `rel` is, or is inside,
    among `kinds`, the most specific kind first; None for a file of no format or fixture
    directory."""
    known = set(names()) | set(fixture_dirs())
    for kind in sorted(kinds, key=lambda k: len(TEMPLATES[k]), reverse=True):
        m = re.fullmatch(_pattern(kind, "[a-z0-9_-]+") + "(?:/.*)?", rel)
        if m and (found := _name(m)) in known:
            return kind, found
    return None


def rel(path: Path) -> str:
    """`path` relative to the root, with `/`."""
    return path.relative_to(ROOT).as_posix()


def as_json() -> str:
    """`paths.json`: the shared locations JS and the justfile read, and the templates."""
    shared = {k.lower(): rel(v) for k, v in globals().items()
              if k.isupper() and isinstance(v, Path) and v != ROOT}
    return json.dumps({"shared": shared, "templates": TEMPLATES}, indent=2) + "\n"


def main(argv: list[str]) -> int:
    if len(argv) == 3 and argv[1] in TEMPLATES:
        print(template(argv[1], argv[2]))
        return 0
    if len(argv) == 2 and argv[1].upper() in globals() and isinstance(globals()[argv[1].upper()], Path):
        print(rel(globals()[argv[1].upper()]))
        return 0
    print(f"usage: {argv[0]} <kind> <format> | <shared location>; kinds: {', '.join(TEMPLATES)}",
          file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
