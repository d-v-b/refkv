"""The lists of fixtures a profile changed after the freeze (conformance/zarrify/revised/README.md)."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import paths

sys.path.append(str(paths.ZARRIFY_CONFORMANCE))
from revised_fixtures import names_of


def test_each_list_is_sorted_and_names_its_formats_fixtures():
    lists = paths.each("revised")
    assert lists
    for name, path in lists.items():
        names = names_of(path)
        assert names == sorted(set(names)), path.name
        fixtures = {p.name for p in paths.of(name).fixtures.rglob("*")}
        assert not set(names) - fixtures, path.name
