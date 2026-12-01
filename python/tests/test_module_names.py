"""Every module of the tests has a file name of its own. pytest imports a test module by its file
name alone, with its directory put first on sys.path (its default import mode, the tests having no
packages), and the tests import their neighbors the same way (`from test_czi_stored import ...`):
two test modules of one name fail to collect, and a helper of one name as another's imports
whichever directory comes first. The directories are `paths.directories_of_tests`: those of the test
modules pytest collects (the root pyproject.toml's `testpaths`), and those its `pythonpath` puts on
sys.path."""

from collections import defaultdict

import paths


def test_no_two_modules_of_the_tests_share_a_name():
    dirs = paths.directories_of_tests()
    assert any(paths.FORMATS in d.parents for d in dirs), "no format's test module under testpaths"
    where = defaultdict(list)
    for d in dirs:
        for f in d.glob("*.py"):
            if f.name != "conftest.py":  # pytest imports each conftest by its path
                where[f.name].append(paths.rel(f))
    assert {name: found for name, found in where.items() if len(found) > 1} == {}
