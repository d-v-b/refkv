"""Create a new format's directories: `just new-format <p>`, or `python tools/new_format.py <p>`.

A format's files have three homes (design/ARCHITECTURE.md §7
<https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#7-repository-layout>): `formats/<p>/`, its
Rust module `rust/refkv-core/src/formats/<m>/`, and its Python package
`python/src/refkv/formats/<m>/`. This creates the first two, and each directory below them that
`paths.TEMPLATES` names (a template with no suffix names a directory, and one with a suffix a file,
whose directory is created) but those of `LATER`, then prints where the files go.

It writes no file. Each placeholder would fail its kind's checks: a registry entry is built into
the core, which then needs the format's module, and its document must show the entry's CMO; an
empty fixture or table is read as one. Git keeps no empty directory, so the directories are a
local convenience until the files of docs/contributing/adding-a-format.md fill them. The Python
package is not created: a format needs one only for Python code of its own, which most have none
of.

It refuses a name longer than `LONGEST`; a name the registry would refuse (`profiles.NAME`, and a
name whose words join as an existing format's do, as its classes are named); a name whose module
(`<m>`) Rust or Python cannot import, that names a crate the core or the bindings import (`crates`),
that a fixture group has (`paths.GROUPS`), that a module of the core already has where the format's
are mounted beside it, or for which a module of the tests (`paths.directories_of_tests`) already is
`test_<m>.py` or has the prefix `test_<m>_`, the names the tests give a format's modules, even where
none of the new format's would share its name; and a format any of whose homes or files exist.

A dataset layout (a registry entry of kind `layout`, such as `mrc-dataset`) has only a `mod.rs` in its Rust
module's directory, declaring its `Layout`, which `build.rs` mounts as `crate::layouts::<m>`: remove the other files.
"""

from __future__ import annotations

import keyword
import sys
import tomllib
from pathlib import Path

import paths
import profiles

# Rust's strict and reserved keywords (The Rust Reference, "Keywords"), which `pub mod <m>` cannot
# take, as build.rs writes it
RUST_KEYWORDS = frozenset([
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self",
    "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while", "abstract", "become",
    "box", "do", "final", "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
])
# The longest name a format can have. Its name and module become directories and file names
# (`formats/<p>/`, `test_<m>_stored.py`) and, joined with words of their own, identifiers (its
# classes, `<Format>StoredArray`); a file system takes a name of 255 bytes at most, and some tools a
# path of 260 characters. The longest name is a dozen characters long; 64 leaves room for any prefix
# and suffix, and is still a name.
LONGEST = 64
# The crates Rust links without a dependency, each of which a module of that name would shadow
BUILT_IN_CRATES = frozenset(["std", "core", "alloc"])
GUIDE = "docs/contributing/adding-a-format.md"
# The kinds of directory not created, each with why: a directory a format has only later, which a
# check would read, empty, before then
LATER = {
    "changes": "its document's changes, which tools/changelog.py rejects without the document",
    "data": "the files its document names as data, which a format has only when its document names some",
}


def homes(p: str) -> list[str]:
    """The two homes of the format `p`, relative to the root: its directory of everything that is not
    shipped code, and its Rust module's."""
    return [Path(paths.template("profile", p)).parent.as_posix(), paths.template("core", p)]


def directories(p: str) -> list[str]:
    """The directories `create` makes for the format `p`, relative to the root, sorted: its two
    homes, and each directory below them that a template names or holds a file of, but `LATER`'s."""
    found = {Path(h) for h in homes(p)}
    for kind in (k for k in paths.TEMPLATES if k not in LATER):
        t = Path(paths.template(kind, p))
        d = t.parent if t.suffix else t
        if any(d == Path(h) or Path(h) in d.parents for h in homes(p)):
            found.add(d)
    return sorted(d.as_posix() for d in found)


def crates() -> frozenset[str]:
    """The crates the core and the bindings import by name, as Rust names them (`-` as `_`): Rust's
    built-in ones, each crate's own library, and its dependencies of every kind, from its
    Cargo.toml. A format's module of one of these names, mounted beside the others (`formats::<m>`),
    shadows the crate where it is mounted."""
    names = set(BUILT_IN_CRATES)
    for crate in (paths.CORE, paths.BINDINGS):
        cargo = tomllib.loads((crate / "Cargo.toml").read_text(encoding="utf-8"))
        names.add(cargo.get("lib", {}).get("name", cargo["package"]["name"]))
        for table in (cargo, *cargo.get("target", {}).values()):
            for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
                names.update(table.get(kind, {}))
    return frozenset(n.replace("-", "_") for n in names)


def refusal(p: str, root: Path = paths.ROOT) -> str | None:
    """Why the format `p` cannot be created under `root`, or None where it can."""
    if len(p) > LONGEST:
        return f"{p[:LONGEST]}...: longer than a format's name can be, {LONGEST} characters"
    if not profiles.NAME.fullmatch(p):
        return f"{p!r}: not a format's name, which is lowercase letters and digits, in words joined by '-'"
    m = paths.module(p)
    if not m.isidentifier() or keyword.iskeyword(m) or m in RUST_KEYWORDS:
        return f"{p!r}: its module's name, {m!r}, is not one Rust and Python can import"
    if m in crates():
        return f"{p}: its module's name, {m!r}, is a crate's the core or the bindings import"
    if group := next((g for g in paths.GROUPS if paths.module(g) == m), None):
        return f"{p}: its module's name, {m!r}, is the fixture group {group}'s (tools/paths.py's GROUPS)"
    if found := [h for h in (*homes(p), paths.template("python", p)) if (root / h).exists()]:
        return f"{p}: the format exists ({', '.join(found)})"
    joined = profiles.class_name(p, "")
    if other := [n for n in paths.each("profile", root) if profiles.class_name(n, "") == joined]:
        return f"{p}: its classes' and variants' name, {joined!r}, is the format {other[0]}'s"
    # the core's modules beside which its own are mounted: a format's projection in `crate::project`,
    # and its integration test beside the others (and their `common` module)
    for d in (paths.rel(paths.CORE / "src" / "project"), Path(paths.template("core_tests", p)).parent.as_posix()):
        if (root / d / f"{m}.rs").exists() or (root / d / m).is_dir():
            return f"{p}: its module's name, {m!r}, is a module's in {d}"
    # the names of its test modules, test_<m>.py and test_<m>_*.py, reserved for it among every module of
    # the tests: a module of another with the prefix is refused though none of its own shares its name
    if taken := [f.relative_to(root).as_posix()
                 for d in paths.directories_of_tests(root) for f in sorted(d.glob(f"test_{m}*.py"))
                 if f.stem == f"test_{m}" or f.stem.startswith(f"test_{m}_")]:
        return (f"{p}: a module of the tests already is test_{m}.py or has the prefix test_{m}_, which the tests"
                f" reserve for the format's own ({', '.join(taken)})")
    if found := [t for kind in paths.TEMPLATES if (root / (t := paths.template(kind, p))).exists()]:
        return f"{p}: the format exists ({', '.join(found)})"
    return None


def create(p: str, root: Path = paths.ROOT) -> list[str]:
    """Make the directories of the new format `p` under `root` (the repository's root by default),
    and give them, relative to it; a ValueError, and nothing made, where `refusal` gives a reason."""
    if (reason := refusal(p, root)) is not None:
        raise ValueError(reason)
    made = directories(p)
    for d in made:
        (root / d).mkdir(parents=True, exist_ok=True)
    return made


def main(argv: list[str], root: Path = paths.ROOT) -> int:
    if len(argv) != 2:
        print(f"usage: {argv[0]} <format>", file=sys.stderr)
        return 2
    p = argv[1]
    try:
        made = create(p, root)
    except ValueError as e:
        print(e, file=sys.stderr)
        return 1
    print(f"created the directories of {p} (git keeps none until a file is in it):")
    print("".join(f"  {d}/\n" for d in made), end="")
    print(f"next: {GUIDE}, in order, beginning with the registry entry, {paths.template('profile', p)}")
    print(f"({GUIDE}#51-the-registry), then `just profiles`. Where each kind of file goes:")
    width = max(map(len, paths.TEMPLATES))
    print("".join(f"  {kind + ':':<{width + 1}} {paths.template(kind, p)}\n" for kind in paths.TEMPLATES), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
