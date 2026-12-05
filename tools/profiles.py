"""The profile registry, formats/<name>/profile.json (one file per profile), and what
derives from it.

    uv run python tools/profiles.py          # write the derived files
    uv run python tools/profiles.py check    # fail if any derived file is stale, or a CMO copy
    uv run python tools/profiles.py sample   # one accepted fixture of each file profile

The registry is the one place a profile's identity is written, one file per profile so that
two profiles added at once never touch the same file: its name (the file's), its convention's
title, UUID and version, its kind (a file input, a store input, both, or a dataset layout,
which is a convention but no profile), its store run in the Rust core (`store_run`: null for none;
`form` "listed" for a store a listing finds, with `root_keys`, the keys that choose the profile for a
store input (spec/zarrify.md §1.4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): its `precedence` among
the store profiles' (lower first), and `names`, keys at the root any one of which chooses it, or
`suffix`, which a key at any depth ending in it chooses it by; or, for a file read with the files beside it
(spec/zarrify.md §1.8 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#18-files-read-as-stores>),
"always" or "on_demand", with `named`, the named file as a rejection names it, `section`, the anchor of
the section of its document that specifies this, and `case` true where its writers name files in another
case than they have),
the precedence of its signature or detector among the file profiles' (`sniff`, lower first, ties
by name; null for none: the order in which a file of unknown format is tested, src/run/choose.rs),
for a profile that refines another, the container whose parser reads it (`chosen_by`: TIFF's parser
reads NDPI and QPTIFF, HDF5's IMS and H5J, and Zarr v2's OME-Zarr), which for a profile with neither
and no root keys is also the one that chooses it, the kind of coded streams its arrays hold, which
the `refkv.stream`
codec decodes (`media`: "audio" for a profile of audio streams alone, "video" for one whose
streams include video, or null for none), the suffixes of its fixture files,
the revision its frozen reference twin records (null: none), and the phrases the indexes describe
it by. Everything else is derived from it:

- at build or load time, by each host, from the files themselves: the Rust core's
  `build.rs` (which reads ../../formats from the crate; the Python sdist holds the registry beside
  the crates, staged by python/tools/registry.py), which the Python host reads
  through `refkv._core.registry`; the browser code's `#profiles` (js/src/zarrify/); and the
  demo page's formats sentence, examples and credits (js/build.mjs, from each profile's
  formats/<name>/demo.html);
- when the documentation site is built (docs-site/, `just docs`), the cross-format blocks of the
  documents, where the profiles' own documents come together: the profile tables of
  spec/zarrify.md, spec/conventions.md and docs/zarrify/README.md, each format's stored arrays,
  the index of the profiles that return a description and the list of where each format's source
  metadata is, each between a pair of marker
  comments (`<!-- profiles:<block> -->` and `<!-- /profiles -->`), rendered by
  tools/blocks.py and never committed, so that a format's own files are all that adding it
  edits;
- here, the Python package's source and store classes, one per profile
  (python/src/refkv/pipeline/profile_classes.py, written whole, which refkv.zarrify re-exports):
  code, so that a type checker reads them; python/pyproject.toml's entry points; the root
  pyproject.toml's pyrefly search-path for each format's tests (formats/<p>/tests), whose modules
  import their neighbors; and tools/paths.json, where the repository keeps each kind of file
  (tools/paths.py), for the JS, the justfile and the workflows, with every format's name, so
  that the Rust core's build (rust/refkv-core/build.rs), which watches it, sees a format added.

Adding a format is its registry file and its own files; `just profiles` then regenerates the
classes. `tools/test_profiles.py` checks that the derived files are current (`just
sections` runs it).

The documents also write out each convention's metadata object (CMO, spec/conventions.md §1
<https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#1-conventions>), which is
derived from the registry but copied by hand, to be read in place. `check` checks the copies:
every CMO of refkv's conventions in spec/ and docs/ MUST be
the one the registry gives (`cmo`), and each format's document MUST show its own in its
declaration, its section 1. `cmo` is what refkv writes, `refkv.profiles.convention`,
as python/tests/test_zarrify_conventions.py checks (this tool does not import refkv, whose
Rust core it would have to build).
"""

from __future__ import annotations

import ast
import contextlib
import json
import os
import re
import sys
import textwrap
import tomllib
from pathlib import Path

import paths

ROOT = paths.ROOT
KINDS = ("file", "store", "both", "layout")
STORE_RUN_FORMS = ("listed", "always", "on_demand")
CONVENTION_KEY = "refkv_zarrified"
SITE = "https://d-v-b.github.io/refkv"  # the documentation site (docs-site/)
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")
NAME = re.compile(r"[a-z0-9]+(-[a-z0-9]+)*")  # a profile's name: lowercase words of letters and digits, joined by `-`
# A flat JSON object with a member "uuid", as a CMO is written (its members are strings).
CMO_TEXT = re.compile(r'\{[^{}]*"uuid"\s*:[^{}]*\}')
MEDIA = (None, "audio", "video")
FIELDS = ("name", "title", "uuid", "version", "kind", "store_run", "sniff", "chosen_by", "media", "suffixes",
          "reference", "source", "inputs", "for")


def load() -> list[dict]:
    """The registry's entries, by name, validated; an error when it has none, so that a moved
    registry is not read as an empty one."""
    files = paths.each("profile", ROOT)
    if not files:
        raise ValueError(f"no registry entry in {ROOT / paths.rel(paths.FORMATS)}")
    entries = []
    for name, path in files.items():
        e = json.loads(path.read_text(encoding="utf-8"))
        if e.get("name") != name:
            raise ValueError(f"{path.parent.name}/{path.name}: not in its profile's directory, {e.get('name')!r}")
        entries.append(e)
    return validate(sorted(entries, key=lambda e: e["name"]))


def validate(entries: list[dict]) -> list[dict]:
    for e in entries:
        if tuple(e) != FIELDS:
            raise ValueError(f"{e.get('name')}: the members must be {FIELDS}, in that order")
        if not NAME.fullmatch(e["name"]):
            raise ValueError(f"{e['name']!r}: not a profile name")
        if e["kind"] not in KINDS:
            raise ValueError(f"{e['name']}: kind {e['kind']!r} is not one of {KINDS}")
        if e["sniff"] is not None and (type(e["sniff"]) is not int or e["kind"] not in ("file", "both")):
            raise ValueError(f"{e['name']}: only a file profile has a signature, whose precedence is an integer")
        validate_store_run(e)
        chosen = e["kind"] == "layout" or e["sniff"] is not None or chosen_by_keys(e)
        if e["chosen_by"] is None and not chosen:
            raise ValueError(f"{e['name']}: a profile with no signature, detector or root keys names the profile "
                             "that chooses it")
        if e["chosen_by"] is not None and (e["kind"] == "layout" or chosen_by_keys(e) or e["chosen_by"] == e["name"]):
            raise ValueError(f"{e['name']}: a layout or a profile with root keys names no container, and no "
                             "profile names itself")
        if e["media"] not in MEDIA or (e["media"] is not None and e["kind"] == "layout"):
            raise ValueError(f"{e['name']}: media {e['media']!r} is not one of {MEDIA}, or is a layout's")
        if bool(e["suffixes"]) != (e["kind"] in ("file", "both")):
            raise ValueError(f"{e['name']}: a file input has suffixes, a store or layout none")
        if not UUID.fullmatch(e["uuid"]):
            raise ValueError(f"{e['name']}: {e['uuid']!r} is not a UUID")
    precedences = [keys["precedence"] for _, keys in root_keys(entries)]
    if len(set(precedences)) != len(precedences):
        raise ValueError("two store profiles' root_keys share a precedence")
    named = [k for _, keys in root_keys(entries) for k in keys.get("names", [])]
    if len(set(named)) != len(named):
        raise ValueError("two store profiles' root_keys name one key")
    # a suffix chooses its profile for every key that ends in it, so one ahead of another profile's
    # keys would take those keys from that profile
    for i, (e, keys) in enumerate(root_keys(entries)):
        later = [k for _, other in root_keys(entries)[i + 1:]
                 for k in [*other.get("names", []), other.get("suffix")] if k]
        if "suffix" in keys and any(k.endswith(keys["suffix"]) for k in later):
            raise ValueError(f"{e['name']}: its root_keys suffix chooses it for a later store profile's key")
    # a file profile is chosen by one with a signature, a store profile by one with root keys, and a
    # profile of both by either
    signed = {e["name"] for e in entries if e["sniff"] is not None}
    keyed = {e["name"] for e in entries if chosen_by_keys(e)}
    choosers = {"file": signed, "store": keyed, "both": signed | keyed}
    # a container is no other's refinement: its parser reads its refinements' files
    refinements = {e["name"] for e in entries if e["chosen_by"] is not None}
    for e in entries:
        if e["chosen_by"] is not None and (e["chosen_by"] not in choosers.get(e["kind"], set())
                                           or e["chosen_by"] in refinements):
            raise ValueError(f"{e['name']}: chosen by {e['chosen_by']!r}, which is not a profile with a signature "
                             "(a file profile's) or with root keys (a store profile's), or is another's refinement")
    for key in ("name", "uuid"):
        values = [e[key] for e in entries]
        if len(set(values)) != len(values):
            raise ValueError(f"two entries share a {key}")
    # the Python classes and build.rs's variants join the name's words, so `hdf-5` would be `hdf5`'s
    joined = [class_name(e["name"], "") for e in entries]
    if len(set(joined)) != len(joined):
        raise ValueError("two entries' names join to one class name (their words, capitalized)")
    return entries


def validate_store_run(e: dict) -> None:
    run = e["store_run"]
    if run is None:
        return
    if not isinstance(run, dict) or run.get("form") not in STORE_RUN_FORMS:
        raise ValueError(f"{e['name']}: store_run must be null, or have a form of {STORE_RUN_FORMS}")
    if run["form"] == "listed":
        if set(run) != {"form", "root_keys"} or e["kind"] not in ("store", "both"):
            raise ValueError(f"{e['name']}: a listed store run is a store input's, with the members `form` and "
                             "`root_keys`")
        validate_root_keys(e["name"], run["root_keys"])
    else:
        if set(run) - {"form", "named", "section", "case"} or not {"named", "section"} <= set(run):
            raise ValueError(f"{e['name']}: a store run of a file has `named` and `section`, and may have `case`")
        if e["kind"] != "file" or run.get("case", True) is not True:
            raise ValueError(f"{e['name']}: a store run of a file is a file profile's, and `case` is only ever true")


def validate_root_keys(name: str, keys: object) -> None:
    """A listed store run's `root_keys`: its `precedence`, an integer, and either `names`, the
    keys at a store's root any one of which chooses the profile, or `suffix`, which a key at any
    depth that ends in it chooses the profile by."""
    if (not isinstance(keys, dict) or type(keys.get("precedence")) is not int
            or set(keys) not in ({"precedence", "names"}, {"precedence", "suffix"})):
        raise ValueError(f"{name}: root_keys has an integer `precedence`, and `names` or `suffix`")
    names = keys["names"] if "names" in keys else [keys["suffix"]]
    if (not isinstance(names, list) or not names or len(set(map(str, names))) != len(names)
            or any(not isinstance(k, str) or not k.strip() or ("names" in keys and "/" in k) for k in names)):
        raise ValueError(f"{name}: root_keys names keys at the root (no `/`), or a suffix, never empty, "
                         "and no key twice")


def chosen_by_keys(e: dict) -> bool:
    """Whether a store's keys choose the entry's profile: its store run has `root_keys`."""
    return isinstance(e["store_run"], dict) and "root_keys" in e["store_run"]


def root_keys(entries: list[dict]) -> list[tuple[dict, dict]]:
    """(entry, root_keys) of each profile a store's keys choose, in the order they are tested:
    by `precedence`."""
    return sorted(((e, run["root_keys"]) for e in entries if (run := e["store_run"]) and "root_keys" in run),
                  key=lambda c: c[1]["precedence"])


def profiles(entries: list[dict]) -> list[dict]:
    """The profiles (the entries that are not dataset layouts), by name."""
    return [e for e in entries if e["kind"] != "layout"]


def input_kind(e: dict) -> str:
    return {"file": "file", "store": "store", "both": "file or store"}[e["kind"]]


def profile_heading(e: dict) -> tuple[str, str]:
    """The number and text of the profile's heading in its document (`## <n>. <T> profile`, the
    first heading of its Part 2)."""
    doc = paths.template("spec", e["name"])
    text = (ROOT / doc).read_text(encoding="utf-8")
    part2 = text.find("\n# Part 2")
    m = re.search(r"^## (\d+)\. (.* profile)$", text[part2:], re.MULTILINE) if part2 >= 0 else None
    if m is None:
        raise ValueError(f"{e['name']}: {doc} has no Part 2 heading `## <n>. <T> profile`")
    return m.group(1), m.group(2)


def slug(text: str) -> str:
    return re.sub(r"[^\w\- ]", "", text.lower()).replace(" ", "-")


def class_name(name: str, suffix: str) -> str:
    """A profile's class: its name's parts, capitalized, and `suffix` (`ome-zarr`, "Store": `OmeZarrStore`)."""
    return "".join(part[:1].upper() + part[1:] for part in name.split("-")) + suffix


def classes(entries: list[dict]) -> list[tuple[str, str, dict]]:
    """(class, base, entry) of each profile's source and store classes, by class name: a file
    profile's `<Name>Source`, a store profile's `<Name>Store`, and both for a profile of both."""
    bases = {"file": ["Source"], "store": ["Store"], "both": ["Source", "Store"]}
    return sorted(((class_name(e["name"], b), b, e) for e in entries for b in bases.get(e["kind"], [])),
                  key=lambda c: c[0])


def classes_module(entries: list[dict]) -> str:
    """python/src/refkv/pipeline/profile_classes.py: the classes, as code a type checker reads."""
    out = [*'''"""The source and store classes, one per profile of the registry (spec/zarrify.md §1.7
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>):'''.splitlines(),
           "written by tools/profiles.py from formats/*/profile.json (`just profiles`; `just sections`",
           'checks that it is current). Edit the registry, not this file."""',
           "",
           "from __future__ import annotations",
           "",
           "from dataclasses import dataclass",
           "from typing import ClassVar",
           "",
           "from refkv.pipeline.options import Source, Store"]
    for cls, base, e in classes(entries):
        what = "a file" if base == "Source" else "a store"
        untested = "its first bytes" if base == "Source" else "its root's keys"
        doc = textwrap.wrap(f'"""{e["source"]}: {what} the `{e["name"]}` profile reads, {untested} untested '
                            f'(`{base}` lists its read options)."""', 96, initial_indent="    ",
                            subsequent_indent="    ")
        out += ["", "", "@dataclass(frozen=True)", f"class {cls}({base}):", *doc, "",
                f'    profile: ClassVar[str] = "{e["name"]}"']
    names = [cls for cls, _, _ in classes(entries)]
    out += ["", "", "# each class, by its name", "CLASSES: dict[str, type[Source | Store]] = {"]
    out += [f'    "{n}": {n},' for n in names] + ["}", "", "__all__ = ["] + [f'    "{n}",' for n in names] + ["]", ""]
    return "\n".join(out)


# the files written whole
FILES = {paths.rel(paths.PROFILE_CLASSES): classes_module}

PYPROJECT = paths.rel(paths.PYPROJECT)


def _module(path: Path) -> str:
    """The dotted name of the Python module at `path`, under python/src."""
    parts = path.relative_to(paths.PYTHON_SRC).with_suffix("").parts
    return ".".join(parts[:-1] if parts[-1] == "__init__" else parts)


def _constant(node: ast.expr) -> str | None:
    return node.value if isinstance(node, ast.Constant) and isinstance(node.value, str) else None


def _class_constants(cls: ast.ClassDef, member: str) -> list[str]:
    """The string constants a class body assigns to `member` (`name = "…"`, `name: T = "…"`)."""
    out = []
    for s in cls.body:
        target, value = ((s.targets[0], s.value) if isinstance(s, ast.Assign) and len(s.targets) == 1
                         else (s.target, s.value) if isinstance(s, ast.AnnAssign) else (None, None))
        if (isinstance(target, ast.Name) and target.id == member and value is not None
                and (text := _constant(value)) is not None):
            out.append(text)
    return out


def codecs(tree: ast.Module) -> list[tuple[str, str]]:
    """(name, object) of each codec a module defines: a module-level `register_codec("<name>",
    <Class>)`."""
    out = []
    for node in tree.body:
        call = node.value if isinstance(node, ast.Expr) and isinstance(node.value, ast.Call) else None
        if (call is not None and isinstance(call.func, ast.Name) and call.func.id == "register_codec"
                and len(call.args) == 2 and (name := _constant(call.args[0])) is not None
                and isinstance(call.args[1], ast.Name)):
            out.append((name, call.args[1].id))
    return out


def data_types(tree: ast.Module) -> list[tuple[str, str]]:
    """(name, object) of each data type a module defines: a top-level class with a `_zarr_v3_name`."""
    return [(name, node.name) for node in tree.body if isinstance(node, ast.ClassDef)
            for name in _class_constants(node, "_zarr_v3_name")]


def layouts(tree: ast.Module) -> list[tuple[str, str]]:
    """(name, object) of each layout a module defines: a top-level class with a `name` and a
    `write` method (spec/layout.md's plugin)."""
    return [(name, node.name) for node in tree.body
            if isinstance(node, ast.ClassDef)
            and any(isinstance(s, ast.FunctionDef) and s.name == "write" for s in node.body)
            for name in _class_constants(node, "name")]


# Each entry-point group of python/pyproject.toml this writes, and what finds its entries in a
# module: zarr loads a codec or data type by name through its entry point, and refkv a layout
# plugin, so each module that defines one has one, and maturin cannot generate them (#459, its section 3.6).
# They are found in every module of the package, wherever it is, so that moving a module (to its
# format's directory, `paths.of(p).python`) edits no list here.
ENTRY_POINTS = {
    "zarr.codecs": codecs,
    "zarr.data_type": data_types,
    "refkv.layouts": layouts,
}


def package() -> list[tuple[Path, ast.Module]]:
    """Each module of the package, by path, with its syntax tree."""
    return [(path, ast.parse(path.read_text(encoding="utf-8"), str(path)))
            for path in sorted(paths.PACKAGE.rglob("*.py"))]


def definitions(group: str, modules: list[tuple[Path, ast.Module]] | None = None) -> list[tuple[str, Path, str]]:
    """(name, module, object) of each entry point of `group` the package's `modules` define (by
    default, read now), by module."""
    find = ENTRY_POINTS[group]
    return [(name, path, f"{_module(path)}:{obj}") for path, tree in (package() if modules is None else modules)
            for name, obj in find(tree)]


def _in_python(found: list[Path]) -> str:
    """Where the modules `found` are, from python/ (where pyproject.toml is): the module, or the
    directory that holds them all, with a `/` after it."""
    if len(found) == 1:
        return found[0].relative_to(paths.PYPROJECT.parent).as_posix()
    common = Path(os.path.commonpath(found))
    return common.relative_to(paths.PYPROJECT.parent).as_posix() + "/"


GENERATED = "# written by tools/profiles.py (`just profiles`)"


def _toml_key(name: str) -> str:
    return name if re.fullmatch(r"[A-Za-z0-9_-]+", name) else json.dumps(name)


def pyproject(text: str) -> str:
    """python/pyproject.toml's `text` with each table of ENTRY_POINTS written from its modules: the
    lines after the table's header, up to a blank line, the next table or a comment of another's."""
    lines = text.split("\n")
    want = {}
    modules = package()
    for group in ENTRY_POINTS:
        header = f'[project.entry-points."{group}"]'
        if header not in lines:
            raise ValueError(f"{PYPROJECT}: no table {header}")
        start = lines.index(header) + 1
        # the table's lines: up to a blank line, the next table, or a comment not written here
        end = next((i for i in range(start, len(lines)) if not lines[i] or lines[i].startswith("[")
                    or (lines[i].startswith("#") and not lines[i].startswith(GENERATED))), len(lines))
        found = definitions(group, modules)
        if not found:
            raise ValueError(f"{group}: no module of {_in_python([paths.PACKAGE])} defines an entry point")
        entries = sorted((n, o) for n, _, o in found)
        if len({n for n, _ in entries}) != len(entries):
            raise ValueError(f"{group}: two entry points share a name")
        want[group] = dict(entries)
        where = _in_python(sorted({path for _, path, _ in found}))
        lines[start:end] = [f"{GENERATED} from {where}: edit those, not this",
                            *(f"{_toml_key(n)} = {json.dumps(o)}" for n, o in entries)]
    out = "\n".join(lines)
    # whatever the file's layout around the tables, what it now declares is what was found
    try:
        written = tomllib.loads(out).get("project", {}).get("entry-points", {})
    except tomllib.TOMLDecodeError as e:
        raise ValueError(f"{PYPROJECT}: not TOML once its entry points are written ({e}); keep each table's "
                         "lines together, after its header, up to a blank line") from None
    for group, entries in want.items():
        if written.get(group) != entries:
            raise ValueError(f"{PYPROJECT}: its table {group} is not what was found once written; keep each "
                             "table's lines together, after its header, up to a blank line")
    return out


WORKSPACE_PYPROJECT = paths.rel(paths.WORKSPACE_PYPROJECT)
# The lines of the root pyproject.toml's pyrefly `search-path` this writes, between these two
# markers: the directory of each format's tests (`paths.of(p).tests`), whose modules import one
# another and the helpers beside them, as pytest puts a test module's directory on sys.path.
# pyrefly reads no glob there, so each directory that holds a module is a line (`searched_tests`).
SEARCH_PATH_BEGIN = f"{GENERATED} from each format's tests ({paths.TEMPLATES['tests']}): edit those, not this"
SEARCH_PATH_END = "# end of what tools/profiles.py writes"


def searched_tests(root: Path = ROOT) -> list[str]:
    """Each format's tests' directory under `root` that holds a module, relative to it: not one of
    its case table alone, nor one that a checkout of another branch left with only its
    `__pycache__`."""
    return [d.relative_to(root).as_posix() for d in paths.each("tests", root).values() if any(d.glob("*.py"))]


def search_path(text: str, dirs: list[str]) -> str:
    """The root pyproject.toml's `text` with the lines of its pyrefly `search-path` between the
    markers (SEARCH_PATH_BEGIN, SEARCH_PATH_END) written: each of `dirs`, a line each."""
    lines = text.split("\n")
    begins, ends = ([i for i, line in enumerate(lines) if line.strip() == mark]
                    for mark in (SEARCH_PATH_BEGIN, SEARCH_PATH_END))
    if len(begins) != 1 or len(ends) != 1:
        raise ValueError(f"{WORKSPACE_PYPROJECT}: not one of each marker of the tests' search-path "
                         f"({SEARCH_PATH_BEGIN!r}, {SEARCH_PATH_END!r})")
    begin, end = begins[0], ends[0]
    if end < begin:
        raise ValueError(f"{WORKSPACE_PYPROJECT}: the end marker of the tests' search-path is before its start")
    indent = lines[begin][: len(lines[begin]) - len(lines[begin].lstrip())]
    lines[begin + 1:end] = [f"{indent}{json.dumps(d)}," for d in dirs]
    out = "\n".join(lines)
    try:
        written = tomllib.loads(out).get("tool", {}).get("pyrefly", {}).get("search-path", [])
    except tomllib.TOMLDecodeError as e:
        raise ValueError(f"{WORKSPACE_PYPROJECT}: not TOML once the tests' search-path is written ({e}); keep "
                         "its markers inside [tool.pyrefly]'s search-path") from None
    if not set(dirs) <= set(written):
        raise ValueError(f"{WORKSPACE_PYPROJECT}: the tests' directories are not in [tool.pyrefly]'s "
                         "search-path once written; keep its markers inside it")
    return out


def derived(entries: list[dict]) -> dict[str, str]:
    """Each derived file's path and content: the files written whole, python/pyproject.toml
    with its entry points written, the root pyproject.toml with its tests' search-path written,
    and tools/paths.json."""
    out = {path: make(entries) for path, make in FILES.items()}
    out[PYPROJECT] = pyproject((ROOT / PYPROJECT).read_text(encoding="utf-8"))
    out[WORKSPACE_PYPROJECT] = search_path((ROOT / WORKSPACE_PYPROJECT).read_text(encoding="utf-8"), searched_tests())
    out[paths.rel(paths.PATHS_JSON)] = paths.as_json()
    return out


def stale() -> list[str]:
    """The derived files whose content is not the registry's."""
    return [path for path, text in derived(load()).items()
            if not (ROOT / path).is_file() or (ROOT / path).read_text(encoding="utf-8") != text]


def cmo(e: dict) -> dict:
    """The CMO of an entry's convention, as refkv writes it (spec/conventions.md §1
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#1-conventions>): at version 0,
    which has no tag, its URLs are the documentation site's names for the convention,
    `conventions/<p>/` and `conventions/<p>/schema.json`; at version N, the tag's files."""
    p, n = e["name"], e["version"]
    if n == 0:
        schema_url, spec_url = f"{SITE}/conventions/{p}/schema.json", f"{SITE}/conventions/{p}/"
    else:
        # a tag's files where they were at the tag, so not from tools/paths.py, which names where
        # they are now; a move that changes these paths keeps the URLs of the tags before it. Until
        # then they are the templates', which this module's test, the core's and JS's check
        t = f"zarrify-{p}-v{n}"
        schema_url = f"https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/{t}/formats/{p}/schema.json"
        spec_url = f"https://github.com/d-v-b/refkv/blob/{t}/formats/{p}/spec.md"
    return {
        "uuid": e["uuid"],
        "schema_url": schema_url,
        "spec_url": spec_url,
        "name": CONVENTION_KEY,
        "description": f"The Zarr layout of a {e['title']} source zarrified by refkv, and the source's metadata",
    }


def documents() -> dict[str, str]:
    """The documents that may copy a CMO, by path from the repository's root: the Markdown of
    spec/ and of docs/, and each format's files that the documentation site renders
    (`paths.RENDERED`), wherever they are."""
    found = {q for d in (paths.SPEC, paths.DOCS) for q in (ROOT / paths.rel(d)).rglob("*.md")}
    found |= set(paths.rendered(ROOT))
    return {p.relative_to(ROOT).as_posix(): p.read_text(encoding="utf-8") for p in sorted(found)}


def declaration(text: str) -> str:
    """A format's document's declaration: its section 1, up to its section 2."""
    m = re.search(r"^## 1\. .*?(?=^## 2\. )", text, re.MULTILINE | re.DOTALL)
    return m.group(0) if m else ""


def cmo_errors(entries: list[dict], texts: dict[str, str]) -> list[str]:
    """In `texts` (each document's path and Markdown): each copy of a CMO of refkv's conventions
    that is not the registry's, and each format's document whose declaration does not show its
    own. A copy of refkv's is a flat object with a member "uuid" that is an entry's UUID, or that
    names the key `refkv_zarrified` and has a UUID (not a placeholder, as in spec/conventions.md §1
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#1-conventions>)."""
    by_uuid = {e["uuid"]: e for e in entries}
    out = []
    for path, text in texts.items():
        for m in CMO_TEXT.finditer(text):
            where = f"{path}:{text.count(chr(10), 0, m.start()) + 1}"
            try:
                value = json.loads(m.group(0))
            except json.JSONDecodeError:
                value = None
            uuid = value.get("uuid") if isinstance(value, dict) else None
            if uuid in by_uuid:
                want = cmo(by_uuid[uuid])
                if value != want:
                    out.append(f"{where}: not the CMO of {by_uuid[uuid]['name']}, which is {json.dumps(want)}")
            elif value is None and any(u in m.group(0) for u in by_uuid):
                out.append(f"{where}: a CMO of refkv's that is not JSON")
            elif isinstance(value, dict) and value.get("name") == CONVENTION_KEY and UUID.fullmatch(str(uuid)):
                out.append(f"{where}: a CMO of refkv's whose UUID is no registry entry's")
    for e in entries:
        path = paths.template("spec", e["name"])
        shown = []
        for m in CMO_TEXT.finditer(declaration(texts.get(path, ""))):
            with contextlib.suppress(json.JSONDecodeError):
                shown.append(json.loads(m.group(0)))
        if cmo(e) not in shown:
            out.append(f"{path}: its declaration (section 1) does not show its CMO")
    return out


def sample(entries: list[dict]) -> list[str]:
    """One fixture of each profile that reads a file, as a path from the repository's root: the
    first, by name, of its suffixes under formats/<p>/fixtures that is not named as rejected
    (`unsupported_*`, `*_reject_*`; conformance/zarrify/HARNESS.md)."""
    out = []
    for e in entries:
        here = ROOT / paths.template("fixtures", e["name"])
        files = sorted(p for s in e["suffixes"] for p in here.glob(f"*{s}")
                       if "reject" not in p.name and not p.name.startswith("unsupported"))
        if files:
            out.append(files[0].relative_to(ROOT).as_posix())
    return out


def main(argv: list[str]) -> int:
    if argv[:1] == ["sample"]:
        print(" ".join(sample(load())))
        return 0
    if argv[:1] == ["check"]:
        outdated = stale()
        for p in outdated:
            print(f"{p}: stale (run `uv run python tools/profiles.py`)", file=sys.stderr)
        errors = cmo_errors(load(), documents())
        for error in errors:
            print(error, file=sys.stderr)
        return 1 if outdated or errors else 0
    entries = load()
    want = {ROOT / path: text for path, text in derived(entries).items()}
    for p, text in want.items():
        # unchanged files keep their times, so that nothing rebuilds for them
        if not p.is_file() or p.read_text(encoding="utf-8") != text:
            p.write_text(text, encoding="utf-8")
    print(f"wrote {len(want)} derived files from {len(entries)} entries")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
