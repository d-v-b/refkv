"""The public API (docs/python-api.md): the names its sections list are each module's `__all__`, both
ways, and each imports; the entry-point groups it lists are the distribution's.

The page is the one list: a section ``## `module` `` lists the module's names as bullets
``- `name`: ...``; a bullet ``- `other.module.*`: ...`` stands for every name of that module's
`__all__`, and `<m>` in its name for each format's package under `refkv.formats` that has the
module (`refkv._modules.format_modules`). The section `## Entry points` lists the groups.
"""

from __future__ import annotations

import importlib
import importlib.metadata
import re
from collections import Counter
from types import ModuleType

import paths
import pytest

from refkv._modules import format_modules

PAGE = paths.DOCS / "python-api.md"
HEADING = re.compile(r"^## (?:`(?P<module>[\w.]+)`|(?P<title>.+))$")
BULLET = re.compile(r"^- `(?P<name>[\w.<>*]+)`:")
ENTRY_POINTS = "Entry points"


def sections() -> dict[str, list[str]]:
    """The page's sections (a module's name, or the title of one that names none) and the names
    their bullets give, in order."""
    found: dict[str, list[str]] = {}
    names: list[str] | None = None
    for line in PAGE.read_text(encoding="utf-8").splitlines():
        if heading := HEADING.match(line):
            key = heading["module"] or heading["title"]
            if key in found:
                raise AssertionError(f"{PAGE.name}: two sections of {key}")
            names = found[key] = []
        elif line.startswith("#") and not line.startswith("# "):  # the page's title alone is above the sections
            raise AssertionError(f"{PAGE.name}: a heading other than a module's or a title: {line}")
        elif line.startswith(("- ", "* ")) and names is not None:
            bullet = BULLET.match(line)
            assert bullet, f"{PAGE.name}: a bullet that names no name: {line}"
            names.append(bullet["name"])
    return found


def modules_of(pattern: str) -> list[ModuleType]:
    """The modules a bullet's `module` names: the module, or, with `<m>`, each format's that has it."""
    if "<m>" not in pattern:
        return [importlib.import_module(pattern)]
    prefix, _, name = pattern.partition(".<m>.")
    if prefix != "refkv.formats" or not name:
        raise AssertionError(f"{PAGE.name}: `<m>` stands for a format's package, refkv.formats.<m>.<module>: {pattern}")
    return list(format_modules(name))


def documented(names: list[str]) -> list[str]:
    """A section's names, each `module.*` as the names of its modules' `__all__`."""
    out: list[str] = []
    for name in names:
        if name.endswith(".*"):
            expanded = modules_of(name.removesuffix(".*"))
            assert expanded, f"{PAGE.name}: no module is {name}"
            out += [n for module in expanded for n in module.__all__]
        else:
            out.append(name)
    return out


MODULES = sorted(k for k in sections() if k != ENTRY_POINTS)


@pytest.mark.parametrize("module", MODULES)
def test_the_documented_names_are_the_modules_all_and_import(module):
    names = documented(sections()[module])
    assert [n for n, k in Counter(names).items() if k > 1] == [], "a name documented twice"
    imported = importlib.import_module(module)
    exported = getattr(imported, "__all__", None)
    assert exported is not None, f"{module} has no __all__"
    assert sorted(set(exported) - set(names)) == [], f"names of {module}.__all__ docs/python-api.md does not list"
    assert sorted(set(names) - set(exported)) == [], f"names docs/python-api.md lists that {module}.__all__ lacks"
    for name in names:
        assert hasattr(imported, name), f"{module}.{name} does not import"


def test_the_documented_entry_point_groups_are_the_distributions():
    groups = {e.group for e in importlib.metadata.distribution("refkv").entry_points}
    assert set(sections()[ENTRY_POINTS]) == groups
