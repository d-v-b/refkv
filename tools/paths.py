"""Where the repository keeps each kind of file: the one place a tool, script or test learns it.

A format's files are spread over several homes (the registry, the spec, the fixtures, the
conformance data, the Rust core). Each kind is named here once, as a template over the format's
name, so that moving a kind of file (#459's step 8 moves most of them to `formats/<p>/`) edits
this module and not the tools that read it. A file of one tool alone, such as a script's
neighbor, stays named where it is used.

In a template, `{p}` is the format's registry name (`ome-zarr`) and `{m}` its module name, the
name with `-` as `_` (`ome_zarr`). The fixtures and the output manifests are kept per fixture
directory, which is a format's name or a group of a format's inputs (`dicom_series`, `GROUPS`);
their templates take that directory as `{p}`, and `GROUP_TEMPLATES` puts a group's in its
format's home.

From Python, put this directory on `sys.path` and `import paths`:

    paths.of("tiff").spec             # Path: <root>/formats/tiff/spec.md
    paths.fixture("tiff/bilevel.tif") # a fixture by its key, as manifests and tables name it
    paths.rel(path)                   # "formats/tiff/spec.md", relative to the root

JS, the justfile and the workflows read the same templates from `paths.json` beside this file,
which `just profiles` writes from `TEMPLATES` (and the formats' names) and `just sections` checks
is current. A shell
can also ask: `python tools/paths.py <kind> <p>` prints one path, relative to the root, and
`python tools/paths.py each <kind>` every existing one of the kind, a line each.
"""

from __future__ import annotations

import functools
import json
import os
import re
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# --- shared locations -------------------------------------------------------------------------

FORMATS = ROOT / "formats"  # one directory per format: formats/<p>/
SPEC = ROOT / "spec"
ZARRIFY = SPEC / "zarrify"  # GRIB's tables (tools/grib_names.py)
ZARRIFY_HUB = SPEC / "zarrify.md"  # the document that indexes them
CONVENTIONS_HUB = SPEC / "conventions.md"
CHANGES = SPEC / "changes"  # the hubs' changes: changes/<name>/ for spec/<name>.md (tools/changelog.py)
PROVENANCE = SPEC / "provenance"
DOCS = ROOT / "docs"
CONTRIBUTING = DOCS / "contributing"  # the contributor guide: adding a format, writing its document
DOCS_SITE = ROOT / "docs-site"
DESIGN = ROOT / "design"
PROPOSALS = DESIGN / "proposals"
HISTORY_TAGS = DESIGN / "HISTORY.md"  # the tags of the records of past states
CONFORMANCE = ROOT / "conformance"
PHKV_FIXTURES = CONFORMANCE / "phkv" / "fixtures"  # the phkv binding's stores the readers' tests read
ZARRIFY_CONFORMANCE = CONFORMANCE / "zarrify"  # the comparison with the frozen reference (HARNESS.md, REVISED.md)
REFERENCE = ZARRIFY_CONFORMANCE / "reference"  # the frozen reference implementation
VZIP_CONFORMANCE = CONFORMANCE / "vzip"
IMPLS = CONFORMANCE / "impls"
RUST = ROOT / "rust"
CORE = RUST / "refkv-core"  # the Rust core
CLI = RUST / "refkv-cli"
CLI_TESTS = CLI / "tests"
BINDINGS = RUST / "refkv-python"  # the Python bindings' crate
TARGET = RUST / "target"
PYTHON = ROOT / "python"  # the refkv distribution
PYPROJECT = PYTHON / "pyproject.toml"
PYTHON_SRC = PYTHON / "src"
PACKAGE = PYTHON_SRC / "refkv"
PROFILE_CLASSES = PACKAGE / "pipeline" / "profile_classes.py"  # a class per profile: tools/profiles.py's
PYTHON_TESTS = PYTHON / "tests"
JS = ROOT / "js"
JS_TESTS = JS / "test"
JS_CONFORMANCE = JS / "conformance"
DEMO = ROOT / "demo"
TOOLS = ROOT / "tools"
WORKSPACE_PYPROJECT = ROOT / "pyproject.toml"  # the uv workspace's, with the tests' and tools' configuration
PATHS_JSON = TOOLS / "paths.json"

# --- each format's files ----------------------------------------------------------------------

TEMPLATES: dict[str, str] = {
    "profile": "formats/{p}/profile.json",  # its registry entry
    "spec": "formats/{p}/spec.md",  # its format document
    "data": "formats/{p}/data",  # the files the document names as data: tables, their generators, copied schemas
    "stored_arrays": "formats/{p}/stored-arrays.md",
    "description": "formats/{p}/description.json",
    "schema": "formats/{p}/schema.json",  # its source metadata's JSON Schema
    "source_metadata": "formats/{p}/source-metadata.py",  # what writes that schema (tools/source_metadata.py)
    "changes": "formats/{p}/changes",  # its document's changes, one file each (tools/changelog.py)
    "docs": "formats/{p}/docs",  # README.md, example.py
    "demo": "formats/{p}/demo.html",  # its examples on the demo page (js/build.mjs)
    "fixtures": "formats/{p}/fixtures",  # {p}: a fixture directory
    "generators": "formats/{p}/generators",  # write_*.py, and the files they read
    "corpus": "formats/{p}/conformance/corpus.txt",  # its public inputs (tools/compare.py, tools/corpus_hash.py)
    "rejects": "formats/{p}/conformance/rejects.json",  # its rejected inputs, with their messages
    "revised": "formats/{p}/conformance/revised.txt",  # its fixtures the frozen reference does not give
    "manifest": "formats/{p}/conformance/manifest.jsonl",  # {p}: a fixture directory (tools/digest.py)
    "tests": "formats/{p}/tests",  # its Python tests, test_<m>.py and test_<m>_*.py, and their helpers
    "cases": "formats/{p}/tests/cases.json",  # its inputs of the example layout's test (test_example_bare.py)
    "budgets": "formats/{p}/tests/budgets.json",  # its inputs read past a limit (python/tests/ir/test_*budget*.py)
    "budget_inputs": "formats/{p}/tests/{m}_budget_inputs.py",  # the builders of the inputs budgets.json names (`make`)
    "core": "rust/refkv-core/src/formats/{m}",  # mod.rs, project.rs and the format's other modules
    "source_model": "rust/refkv-core/src/formats/{m}/schema.json",
    "source_model_doc": "formats/{p}/source-model.md",  # the source model's prose (not a page of the site)
    "core_tests": "rust/refkv-core/tests/{m}.rs",
    "binding": "rust/refkv-python/src/formats/{m}.rs",
    "python": "python/src/refkv/formats/{m}",  # the Python package's modules of the format
    "js_tests": "formats/{p}/js",  # its JS tests (*.test.ts)
    "plan": "formats/{p}/plan.md",  # a large format's plan, written before its document (not a page of the site)
}

# Fixture directories that are not a format's own: each a group of a format's inputs, by the name
# its keys begin with (`dicom_series/...`, as the manifests, the corpus and the test tables name
# them): (its format, its name in its format's home).
GROUPS: dict[str, tuple[str, str]] = {"dicom_series": ("dicom", "series")}

# Where a group's file of a kind is, for each kind whose `{p}` is a fixture directory and whose
# group's file is not the template's with the group's name for `{p}`: `{p}` and `{m}` are its
# format's, `{g}` its name in its format's home.
GROUP_TEMPLATES: dict[str, str] = {"fixtures": "formats/{p}/{g}", "manifest": "formats/{p}/conformance/{g}.jsonl"}


# Each format's files the documentation site renders (docs-site/conf.py's `include_patterns`), which
# are the format's documents the checks of the documents read (tools/profiles.py's `documents`): by
# kind, the kind's file (""), or the Markdown below the kind's directory that the pattern matches, in
# Sphinx's form (`**` crosses directories). A format's other files (its plans, its fixtures' READMEs)
# are not pages.
RENDERED: dict[str, str] = {"spec": "", "stored_arrays": "", "docs": "/**.md", "changes": "/*.md", "data": "/**.md"}


def module(p: str) -> str:
    """The module name of the format `p`: its name with `-` as `_`."""
    return p.replace("-", "_")


def template(kind: str, p: str) -> str:
    """The path of `kind` for the format `p` (or the fixture directory `p`, a group's name of
    `GROUPS`), relative to the root."""
    if p in GROUPS and kind in GROUP_TEMPLATES:
        f, g = GROUPS[p]
        return GROUP_TEMPLATES[kind].format(p=f, m=module(f), g=g)
    return TEMPLATES[kind].format(p=p, m=module(p))


@dataclass(frozen=True)
class Format:
    """The files of one format, each an absolute path (which need not exist); a member for each
    kind of `TEMPLATES`."""

    name: str
    profile: Path
    spec: Path
    data: Path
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
    tests: Path
    cases: Path
    budgets: Path
    budget_inputs: Path
    core: Path
    source_model: Path
    source_model_doc: Path
    core_tests: Path
    binding: Path
    python: Path
    js_tests: Path
    plan: Path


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
    a format's or not, so that a check over them also sees a stray one, and each group's
    (`GROUPS`)."""
    pattern = re.compile(_pattern(kind, "[^/]+"))
    found = {}
    for path in root.glob(template(kind, "*")):
        if m := pattern.fullmatch(path.relative_to(root).as_posix()):
            found[_name(m)] = path
    found |= {g: root / template(kind, g) for g in GROUPS if (root / template(kind, g)).exists()}
    return dict(sorted(found.items(), key=lambda item: item[1]))


def matches(kind: str, rel: str) -> bool:
    """Whether the root-relative path `rel` is a path of `kind`: a match of its template, a
    format's or not (as `each` finds them), or a group's (`GROUPS`)."""
    return re.fullmatch(_pattern(kind, "[^/]+"), rel) is not None or rel in {template(kind, g) for g in GROUPS}


def rendered(root: Path = ROOT) -> list[Path]:
    """Every file under `root` (the repository's root by default) of a kind the documentation site
    renders (`RENDERED`), a format's or not, sorted."""
    return sorted({f for kind, below in RENDERED.items()
                   for f in root.glob(template(kind, "*") + below.replace("**", "**/*")) if f.is_file()})


def directories_of_tests(root: Path = ROOT) -> list[Path]:
    """The directories under `root` (the repository's root by default) whose Python modules share
    one namespace, sorted: those of the test modules pytest collects (the root pyproject.toml's
    `testpaths`), and those its `pythonpath` puts on sys.path. pytest imports a test module by its
    file name alone, with its directory put first on sys.path (its default import mode, the tests
    having no packages), so that no two modules of these directories can share a name."""
    config = tomllib.loads(WORKSPACE_PYPROJECT.read_text(encoding="utf-8"))["tool"]["pytest"]["ini_options"]
    tested = {f.parent for top in config["testpaths"] for pattern in ("test_*.py", "*_test.py")
              for f in (root / top).rglob(pattern)}
    return sorted(tested | {root / d for d in config["pythonpath"]})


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
    """Every fixture directory's name (a format's, or a group of its inputs'), in the order of their
    paths: none reached through a symbolic link."""
    return [name for name, d in each("fixtures").items() if d.is_dir() and not _linked(d)]


def _linked(path: Path) -> bool:
    """Whether `path`, or a directory between the root and it, is a symbolic link."""
    parts = path.relative_to(ROOT).parts
    return any(ROOT.joinpath(*parts[:i]).is_symlink() for i in range(1, len(parts) + 1))


@dataclass(frozen=True)
class FixtureTree:
    """Fixtures by key, `<directory>/<path>`, as the manifests, the corpus and the proxy's `f/` URLs
    name them: each fixture directory by its name, wherever it is. The repository's is
    `fixture_tree()`; `FixtureTree.under(root)` is one laid out as `<root>/<directory>/`, with
    files of its own at `<root>/<name>`, keyed by their names (a directory given to tools/compare.py's
    `--fixtures` may hold some; mutate.py writes every mutant below its profile's directory). Serving and
    listing fixtures through it, never through one root directory, keeps a move of the fixtures (a
    change of `TEMPLATES["fixtures"]`) to this module."""

    dirs: dict[str, Path]  # each fixture directory, or a file at the top, by its name

    @classmethod
    def under(cls, root: Path) -> FixtureTree:
        return cls({e.name: e for e in sorted(root.iterdir())
                    if not e.is_symlink() and (e.is_dir() or e.is_file())})

    def path(self, key: str) -> Path | None:
        """The file or directory of `key`; None for one outside its directory, or of no directory."""
        directory, _, rest = key.strip("/").partition("/")
        rest = "/".join(s for s in rest.split("/") if s)  # as a path reads `a//b`: `a/b`
        top = self.dirs.get(directory)
        if top is None:
            return None
        path = top / rest if rest else top
        return path if path.resolve().is_relative_to(top.resolve()) else None

    def key(self, path: Path) -> str:
        """The key of the file or directory at `path` (a directory's without a trailing `/`)."""
        for name, top in self.dirs.items():
            if path == top or top in path.parents:
                return f"{name}/{path.relative_to(top).as_posix()}".removesuffix("/.")
        raise ValueError(f"{path}: not in a fixture directory")

    def walk(self, under: str = "") -> list[tuple[str, Path, bool]]:
        """(key, path, whether a directory) of everything below the key `under`, or of every
        directory and everything below it when `under` is empty, with no symbolic link nor what one
        leads to, sorted by key."""
        out: list[tuple[str, Path, bool]] = []
        under = "/".join(s for s in under.split("/") if s)  # as `path` reads it
        if under:
            top = self.path(under)
            tops = [(under, top)] if top is not None and top.is_dir() else []
        else:
            tops = [(name, top) for name, top in self.dirs.items() if top.is_dir()]
            out += [(name, top, top.is_dir()) for name, top in self.dirs.items()
                    if top.is_dir() or top.is_file()]
        for key, top in tops:
            for dirpath, dirnames, filenames in os.walk(top):
                here = Path(dirpath)
                dirnames[:] = [d for d in dirnames if not (here / d).is_symlink()]
                rel = here.relative_to(top).as_posix()
                base = key if rel == "." else f"{key}/{rel}"
                out += [(f"{base}/{d}", here / d, True) for d in dirnames]
                out += [(f"{base}/{f}", here / f, False) for f in filenames
                        if not (here / f).is_symlink() and (here / f).is_file()]
        return sorted(out)

    def files(self, under: str = "") -> list[tuple[str, Path]]:
        """(key, path) of every regular file below the key `under`, sorted by key."""
        return [(key, path) for key, path, is_dir in self.walk(under) if not is_dir]


def fixture_tree() -> FixtureTree:
    """The repository's fixtures, by key."""
    return FixtureTree({d: of(d).fixtures for d in fixture_dirs()})


@functools.cache
def _known() -> frozenset[str]:
    """Every format's and fixture directory's name, once per process: `owner` is called for each
    changed file of a branch."""
    return frozenset(names()) | frozenset(fixture_dirs())


def owner(rel: str, kinds: tuple[str, ...] = tuple(TEMPLATES)) -> tuple[str, str] | None:
    """The (kind, name) of a format's file that the root-relative path `rel` is, or is inside,
    among `kinds`, the most specific kind first; None for a file of no format or fixture
    directory."""
    known = _known()
    for g in GROUPS:  # a group's file, in its format's home, before the format's own
        for kind in (k for k in kinds if k in GROUP_TEMPLATES):
            if rel == (t := template(kind, g)) or rel.startswith(f"{t}/"):
                return kind, g
    for kind in sorted(kinds, key=lambda k: len(TEMPLATES[k]), reverse=True):
        m = re.fullmatch(_pattern(kind, "[a-z0-9_-]+") + "(?:/.*)?", rel)
        if m and (found := _name(m)) in known:
            return kind, found
    return None


def rel(path: Path) -> str:
    """`path` relative to the root, with `/`."""
    return path.relative_to(ROOT).as_posix()


def as_json() -> str:
    """`paths.json`: the shared locations JS and the justfile read, the templates, the fixture
    directories' groups and their templates, and every format's name (`names`), so that what
    watches this file sees a format added or removed: rust/refkv-core/build.rs, which builds the
    registry into the core, and `just sections`, which fails until `just profiles` writes it."""
    shared = {k.lower(): rel(v) for k, v in globals().items()
              if k.isupper() and isinstance(v, Path) and v != ROOT}
    return json.dumps({"shared": shared, "templates": TEMPLATES, "groups": GROUPS,
                       "group_templates": GROUP_TEMPLATES, "names": names()}, indent=2) + "\n"


def main(argv: list[str]) -> int:
    if argv[1:] == ["each"]:  # every kind's files, as JS's `each` must give them (js/test/paths.test.ts)
        print(json.dumps({kind: [[name, rel(path)] for name, path in each(kind).items()] for kind in TEMPLATES}))
        return 0
    if len(argv) == 3 and argv[1] == "each" and argv[2] in TEMPLATES:  # for a shell: one path a line
        print("\n".join(rel(path) for path in each(argv[2]).values()))
        return 0
    if len(argv) == 3 and argv[1] in TEMPLATES:
        print(template(argv[1], argv[2]))
        return 0
    if len(argv) == 2 and argv[1].upper() in globals() and isinstance(globals()[argv[1].upper()], Path):
        print(rel(globals()[argv[1].upper()]))
        return 0
    print(f"usage: {argv[0]} <kind> <format> | <shared location> | each [<kind>]; kinds: {', '.join(TEMPLATES)}",
          file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
