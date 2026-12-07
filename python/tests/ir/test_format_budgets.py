"""A format's budget that an input passes is an error naming the limit, `BudgetExceeded`, which the
caller handles by raising that limit (spec/zarrify.md §1.10
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): a limit a valid input can
pass has a name, `<profile>.<name>`, beside the IR's own (`records`, `elements`, `descriptions`,
`rows`). A limit the format's own specification sets is no budget: an input past it is invalid, a
plain rejection.

The rejection tables (formats/<dir>/conformance/rejects.json) say which inputs pass a budget: a
message starting `budget: ` names its limit. Each format's table of budgets
(formats/<p>/tests/budgets.json, `paths.of(p).budgets`) names an input of its own that passes each
of its profile's limits (and refkv's own, where its input is the case), and the tests of its
rejection table whose input passes a resource's limit. Its members, and no others
(`ir_helpers.BUDGET_MEMBERS`), none named twice:

- `about`: a note for the reader;
- `limits`: by a limit of the profile's (`<profile>.<name>`) or of refkv's own, `{"input": <the
  fixture's name in the format's fixture directory>, "value": <a value of the limit it passes>}`;
- `tables`: the same, for a limit of a table a parse result makes on request (`arrays`, `manifest`);
- `layouts`: by a limit a Python layout enforces (a layout's, not the parse's), `{"input": ..., "value":
  ..., "layout": <the layout's name>}`, or with `"make": <a function of the format's
  tests/budget_inputs.py>` in place of `input`, which writes the input into a directory it is given
  and returns its path;
- `resource`: the tests of the format's conformance/rejects.json whose input passes a limit a valid
  input can pass too, each a budget's refusal;
- `ir`: inputs that python/tests/ir/test_budget_errors.py reads past each of the IR's own limits."""

import importlib.util
import json
import re
from pathlib import Path

import paths
import pytest
from ir_helpers import BUDGET_MEMBERS, budget_tables
from outputs import zarrified

from refkv import _core
from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.layouts import Layout
from refkv.zarrify import zarrify


def stated(message: str, value: int) -> bool:
    """Whether `value` is a number of the budget error's `message`, before its `(limit "<name>")`."""
    body = message.split(' (limit "', 1)[0]
    return re.search(rf"(?<![\d.]){value}(?![\d.])", body) is not None


def default(limit: str) -> int | None:
    """The default of the format budget `<profile>.<key>`, its source model's `limits` value; None
    for refkv's own limits, whose defaults depend on the input's size."""
    profile, _, key = limit.partition(".")
    if not key:
        return None
    return json.loads(paths.of(profile).source_model.read_text())["limits"][key]


def states(e: BudgetExceeded, value: int) -> bool:
    """Whether the budget error states `value`, the limit in force, and not the default where the
    caller set another: a caller who set the limit reads the value it set. (A low value may also be
    a number of the message's fixed text, `from 0 to <limit>`; the default's absence still tells a
    message that states the default.)"""
    most = default(e.limit)
    return stated(str(e), value) and (most is None or most == value or not stated(str(e), most))


# the IR's own limits, which python/tests/ir/test_budget_errors.py covers
IR = {"records", "elements", "descriptions", "rows"}

TABLES = paths.each("rejects")
# each rejection table's cases, by (fixture directory, test): two tables may name a test alike
REJECTS = {(d, case["test"]): (paths.of(d).fixtures, case) for d, t in TABLES.items()
           for case in json.loads(t.read_text())["cases"]}

# each format's table of budgets, by the format's name
BUDGETS = budget_tables()

# rejected inputs that pass a limit a valid input can pass too (a resource's, not the format's):
# each is a budget's refusal, naming its limit, by (fixture directory, test)
RESOURCE = [(p, test) for p, b in BUDGETS.items() for test in b.get("resource", [])]


def cases(member: str) -> dict[tuple[str, str], tuple[str, int]]:
    """Each format's cases of `member` (`limits`, `tables`), by (format, limit): the input's fixture
    key and a value of the limit it passes."""
    return {(p, limit): (f"{p}/{case['input']}", case["value"]) for p, b in BUDGETS.items()
            for limit, case in b.get(member, {}).items()}


# each budget: an input of a format and a value of the limit it passes
CASES = cases("limits")

# refkv's limits of the tables a parse result makes on request (`Parsed.manifest()`,
# `Parsed.arrays()`), which no zarrified output makes: an input and a value of the limit it passes
TABLE_CASES = cases("tables")

# the budgets a layout enforces: by (format, limit), the format's case (an input or what makes one)
LAYOUT_CASES: dict[tuple[str, str], dict] = {(p, limit): case for p, b in BUDGETS.items()
                                             for limit, case in b.get("layouts", {}).items()}


def layout_input(p: str, case: dict, directory: Path) -> Path:
    """The input of the format `p`'s layout `case`: its fixture, or the file its `make` function of
    the format's tests/budget_inputs.py writes into `directory`."""
    if "input" in case:
        return paths.fixture(f"{p}/{case['input']}")
    spec = importlib.util.spec_from_file_location(f"{paths.module(p)}_budget_inputs",
                                                  paths.of(p).tests / "budget_inputs.py")
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return getattr(module, case["make"])(directory)


def named(message: str) -> str | None:
    """The limit a budget's message names (`budget: <what> (limit "<name>")`), if it names one."""
    _, sep, tail = message.rpartition('(limit "')
    return tail.removesuffix('")') if sep and tail.endswith('")') else None


def output(path, **options) -> tuple[dict, dict]:
    _, out = zarrified(str(path), **options)
    return out.bytes_entries, out.refs


def test_each_table_of_budgets_has_only_its_members():
    """A format's table of budgets has no member but those the tests read: a misspelled one would
    leave its cases untested."""
    assert BUDGETS, "no format has a table of budgets"
    unknown = {p: sorted(set(b) - BUDGET_MEMBERS) for p, b in BUDGETS.items() if set(b) - BUDGET_MEMBERS}
    assert unknown == {}


def test_no_table_names_a_test_twice():
    """No rejection table names a test twice: a case is its (fixture directory, test)."""
    assert len(REJECTS) == sum(len(json.loads(t.read_text())["cases"]) for t in TABLES.values())


def test_each_resource_rejection_is_a_budget_naming_its_limit():
    """The table's message of each input past a resource's limit is a budget's, naming a limit
    refkv has."""
    assert RESOURCE, "no format names a resource rejection"
    missing = [t for t in RESOURCE if t not in REJECTS]
    assert missing == [], "not tests of their format's rejection table"
    wrong = {t: REJECTS[t][1]["message"] for t in RESOURCE
             if not REJECTS[t][1]["message"].startswith("budget: ")
             or named(REJECTS[t][1]["message"]) not in _core.LIMITS}
    assert wrong == {}


@pytest.mark.parametrize("test", sorted(t for t, (_, c) in REJECTS.items() if c["message"].startswith("budget: ")),
                         ids="/".join)
def test_a_budget_rejection_names_the_limit_the_caller_raises(test):
    """Each table's budget message names a limit refkv has, and reading the input refuses it as
    `BudgetExceeded` with that limit (the inputs are not read with it raised: they are made to pass
    it by far)."""
    directory, case = REJECTS[test]
    limit = named(case["message"])
    assert limit in _core.LIMITS, case["message"]
    with pytest.raises(BudgetExceeded) as e:
        output(directory / case["input"])
    assert e.value.limit == limit


def test_every_format_limit_has_a_case():
    """Each budget of a format has an input of a format's table that passes it at a value of the
    limit."""
    limits, tables = {limit for _, limit in CASES}, {limit for _, limit in TABLE_CASES}
    layouts = {limit for _, limit in LAYOUT_CASES}
    assert limits | tables | layouts == set(_core.LIMITS) - IR
    assert not limits & tables
    assert not (limits | tables) & layouts
    assert set(_core.LIMITS) - IR, "no format names a budget"


def test_a_format_table_names_its_own_profiles_limits():
    """A format's table of budgets names its own profile's limits and refkv's, and those of the
    container whose parser reads its files (its registry entry's `chosen_by`, whose limits bound that
    parser's reads of them), no other profile's."""

    def own(p: str) -> set[str]:
        chosen_by = json.loads(paths.of(p).profile.read_text())["chosen_by"]
        return {paths.module(q) for q in (p, chosen_by) if q is not None}

    others = {(p, limit) for p, limit in [*CASES, *TABLE_CASES, *LAYOUT_CASES]
              if "." in limit and paths.module(limit.partition(".")[0]) not in own(p)}
    assert others == set()


@pytest.mark.parametrize("case", sorted(CASES), ids="/".join)
def test_a_format_limit_passed_is_an_error_and_raised_reads_in_full(case):
    """At the case's value the input passes the limit, `BudgetExceeded` naming it and stating that
    value; raised, the input's output is the one it has at the defaults."""
    limit = case[1]
    key, low = CASES[case]
    path = paths.fixture(key)
    with pytest.raises(BudgetExceeded) as e:
        output(path, limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert output(path, limits={limit: 2**62}) == output(path)


@pytest.mark.parametrize("case", sorted(LAYOUT_CASES), ids="/".join)
def test_a_layout_limit_passed_is_an_error_and_raised_writes_in_full(tmp_path, case):
    """At the case's value the layout's presentation passes the limit, `BudgetExceeded` naming it and
    stating that value, not the layout's own rejection; raised, the store is the one it is at the
    defaults."""
    p, limit = case
    low, layout = LAYOUT_CASES[case]["value"], Layout(LAYOUT_CASES[case]["layout"])
    path = str(layout_input(p, LAYOUT_CASES[case], tmp_path))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(path, layout=layout, limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    written = zarrify(path, layout=layout, limits={limit: 2**62}).mapping
    assert dict(written) == dict(zarrify(path, layout=layout).mapping)


@pytest.mark.parametrize("case", sorted(TABLE_CASES), ids="/".join)
def test_a_table_limit_passed_is_an_error_and_raised_reads_in_full(case):
    """At the case's value the parse result's table passes the limit, `BudgetExceeded` naming it and
    stating that value; raised, the table is the one it is at the defaults."""
    pa = pytest.importorskip("pyarrow")
    limit = case[1]
    key, low = TABLE_CASES[case]
    path = str(paths.fixture(key))

    def table(**opts):
        return pa.table(getattr(read(path, **opts), limit)())

    with pytest.raises(BudgetExceeded) as e:
        table(limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert table(limits={limit: 2**62}).equals(table())
