"""The lists of fixtures a profile changed after the freeze (conformance/zarrify/REVISED.md)."""

import paths
from revised_fixtures import names_of


def test_each_list_is_sorted_and_names_its_formats_fixtures():
    lists = paths.each("revised")
    assert lists
    for name, path in lists.items():
        names = names_of(path)
        assert names == sorted(set(names)), paths.rel(path)
        fixtures = {p.name for p in paths.of(name).fixtures.rglob("*")}
        assert not set(names) - fixtures, paths.rel(path)
