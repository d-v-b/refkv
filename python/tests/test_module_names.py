"""Every module of the tests has a file name of its own. pytest imports a test module by its file
name alone, with its directory put first on sys.path (its default import mode, the tests having no
packages), and the tests import their neighbors the same way (`from test_czi_stored import ...`):
two test modules of one name fail to collect, and a helper of one name as another's imports
whichever directory comes first. The directories are those of the test modules pytest collects
(the root pyproject.toml's `testpaths`), and those its `pythonpath` puts on sys.path."""

import tomllib
from collections import defaultdict

import paths

CONFIG = tomllib.loads(paths.WORKSPACE_PYPROJECT.read_text(encoding="utf-8"))["tool"]["pytest"]["ini_options"]


def test_no_two_modules_of_the_tests_share_a_name():
    tested = {f.parent for top in CONFIG["testpaths"] for pattern in ("test_*.py", "*_test.py")
              for f in (paths.ROOT / top).rglob(pattern)}
    dirs = tested | {paths.ROOT / d for d in CONFIG["pythonpath"]}
    assert tested, "no test module under testpaths"
    where = defaultdict(list)
    for d in sorted(dirs):
        for f in d.glob("*.py"):
            if f.name != "conftest.py":  # pytest imports each conftest by its path
                where[f.name].append(paths.rel(f))
    assert {name: found for name, found in where.items() if len(found) > 1} == {}
