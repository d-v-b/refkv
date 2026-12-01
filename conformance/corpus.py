"""The fixture corpus: the inputs of the fixture directories that the tools and the tests zarrify,
enumerated here once.

An input is named by its key, `<fixture directory>/<path>` (tools/paths.py); `inputs` and
`top_level` end a directory's with `/`, `stores` does not. The inputs are:

- the stores: each directory directly under the fixture directory of a store profile of the
  registry (formats/*/profile.json, `kind` `store` or `both`);
- the files: each regular file of any fixture directory whose name ends in a suffix of a profile
  of the registry (`suffixes`, `.nii.gz` as well as `.gz`), but the files inside a store, which
  are the store's.

The rejected inputs are among them, named so (`rejected`): a tool or test that zarrifies the
corpus checks that their profiles reject them. `top_level` is a wider enumeration, for a test that
lets the profiles choose by the input's own bytes or keys rather than by its name: every file and
directory directly in a fixture directory.

It needs only the standard library and the registry's tools (tools/paths.py, tools/profiles.py), so
that a script without refkv, and CI's `sections` job, can import it. From Python, put this
directory and tools/ on `sys.path` (pytest's `pythonpath` does) and `import corpus`:

    corpus.inputs()                  # every input's key, a store's ending in `/`
    corpus.files(), corpus.stores()  # the files' and the stores' keys
    corpus.inputs(tree)              # those of another tree of fixtures (paths.FixtureTree)
"""

from __future__ import annotations

import functools
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import paths
import profiles


@functools.cache
def _registry() -> tuple[dict, ...]:
    """The registry's entries, read once a process."""
    return tuple(profiles.load())


def store_profiles() -> tuple[str, ...]:
    """The name of each profile that reads a store, in the registry's order."""
    return tuple(e["name"] for e in _registry() if e["kind"] in ("store", "both"))


def suffixes() -> tuple[str, ...]:
    """Each suffix of a file a profile reads, in the registry's order (one suffix may be several
    profiles')."""
    return tuple(dict.fromkeys(s for e in _registry() for s in e["suffixes"]))


def _by_parts(key: str) -> list[str]:
    """The order of keys as the paths they name sort: by their segments."""
    return key.split("/")


def stores(tree: paths.FixtureTree | None = None) -> list[str]:
    """Every store's key in `tree` (the repository's fixtures by default), sorted."""
    tree = paths.fixture_tree() if tree is None else tree
    return sorted((key for p in store_profiles() for key, _, is_dir in tree.walk(p)
                   if is_dir and key.count("/") == 1), key=_by_parts)


def files(tree: paths.FixtureTree | None = None) -> list[str]:
    """Every file input's key in `tree` (the repository's fixtures by default), sorted."""
    tree = paths.fixture_tree() if tree is None else tree
    inside = tuple(f"{s}/" for s in stores(tree))
    ends = suffixes()
    return sorted((key for key, _ in tree.files() if key.rpartition("/")[2].endswith(ends)
                   and not key.startswith(inside)), key=_by_parts)


def inputs(tree: paths.FixtureTree | None = None) -> list[str]:
    """Every input's key in `tree` (the repository's fixtures by default), a store's ending in `/`,
    sorted."""
    return sorted([*files(tree), *(f"{s}/" for s in stores(tree))], key=_by_parts)


def top_level(tree: paths.FixtureTree | None = None) -> list[str]:
    """The key of every file and directory directly in a fixture directory of `tree` (the
    repository's fixtures by default), a directory's ending in `/`, but hidden ones (a name that
    begins with `.`), sorted."""
    tree = paths.fixture_tree() if tree is None else tree
    return sorted((f"{name}/{e.name}" + ("/" if e.is_dir() else "")
                   for name, top in tree.dirs.items() if top.is_dir() for e in top.iterdir()
                   if not e.name.startswith(".") and not e.is_symlink() and (e.is_dir() or e.is_file())),
                  key=_by_parts)


def rejected(key: str) -> bool:
    """Whether the input `key` is one its profile must reject: its name says so, holding `reject`
    (`<profile>_reject_*`, conformance/zarrify/HARNESS.md)."""
    return "reject" in key.rstrip("/").rpartition("/")[2]
