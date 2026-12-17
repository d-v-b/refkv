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
  fixture's name in the format's fixture directory>, "value": <a value of the limit it passes>}`, or
  with `"make": <a function of the format's formats/<p>/tests/<m>_budget_inputs.py>`
  (`paths.of(p).budget_inputs`, its file name its own, as every test module's is) in place of `input` (one of the
  two, and no other member), which writes an input no fixture is into a directory it is given and
  returns its path (`make(directory: Path) -> Path`, the signature of every public function of that
  file); and `"past"`, an input past the limit's default, `{"input": ...}` or `{"make": ...}` (one
  that refuses at the defaults, naming the limit, and reads with it raised: the case's own input is
  within the defaults, so it cannot show that a raised limit reads further), or why there is none,
  `{"exempt": <why>}`. One cutoff decides which: an input past the default is built and read where
  its files are about 32 MiB at most and a test reads it at a small cost in memory and time; past
  that, it is exempt, its reason saying why (too large to build, or too costly to read in a test);
- `described`: the same, for a limit of what only a description in full reads (`refkv.build.read`,
  which describes the stored arrays in full, where `zarrify` does not: a sharded array's shard
  indexes);
- `tables`: the same, for a limit of a table a parse result makes on request (`arrays`, `manifest`);
- `layouts`: by a limit a Python layout enforces (a layout's, not the parse's), the same with
  `"layout": <the layout's name>`;
- `resource`: the tests of the format's conformance/rejects.json whose input passes a limit a valid
  input can pass too, each a budget's refusal;
- `ir`: inputs that python/tests/ir/test_budget_errors.py reads past each of the IR's own limits;
- `read_around`: the markers of the bounds that read around before the format's budgets replaced
  them, each `{"file": <a path from the repository's root>, "text": <a text the file had while the
  bound read around>, "bound": <the limit that bounds it now>, "was": <what it read around>}`, none
  of which python/tests/ir/test_read_around_budgets.py finds left."""

import importlib.util
import inspect
import json
import re
from functools import cache
from pathlib import Path
from types import ModuleType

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


def cases(member: str) -> dict[tuple[str, str], dict]:
    """Each format's cases of `member` (`limits`, `tables`, `layouts`), by (format, limit): the case,
    its input (or what makes one) and a value of the limit it passes."""
    return {(p, limit): case for p, b in BUDGETS.items() for limit, case in b.get(member, {}).items()}


# each budget: an input of a format and a value of the limit it passes
CASES = cases("limits")

# the budgets of what only a description in full reads, which no zarrified output reads
DESCRIBED_CASES = cases("described")

# refkv's limits of the tables a parse result makes on request (`Parsed.manifest()`,
# `Parsed.arrays()`), which no zarrified output makes: an input and a value of the limit it passes
TABLE_CASES = cases("tables")

# the budgets a layout enforces
LAYOUT_CASES = cases("layouts")


# the members of a case of each member of a table: its input (`input` or `make`, one of them), the
# value of the limit it passes, and a layout's name
CASE_MEMBERS = {"limits": {"input", "make", "value", "past"}, "described": {"input", "make", "value", "past"},
                "tables": {"input", "make", "value", "past"}, "layouts": {"input", "make", "value", "layout", "past"}}

# the members of a case's input past the limit's default: the input (`input` or `make`), or why it
# has none (`exempt`), one of them
PAST_MEMBERS = {"input", "make", "exempt"}


# the one parameter of a builder of inputs, the directory it writes into
ONE = inspect.Parameter.POSITIONAL_OR_KEYWORD


def past_of(case: dict) -> dict:
    """The case's input past its limit's default (`past`) where it is an object, else none: a
    malformed one is `test_each_budget_has_an_input_past_its_default_or_says_why_not`'s to report."""
    past = case.get("past")
    return past if isinstance(past, dict) else {}


@cache
def builders(p: str) -> ModuleType | None:
    """The format `p`'s tests/<m>_budget_inputs.py, the builders of its inputs no fixture is, if it has one:
    loaded once, so that the fixtures' writers its builders load are loaded once too."""
    path = paths.of(p).budget_inputs
    if not path.is_file():
        return None
    spec = importlib.util.spec_from_file_location(path.stem, path)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def case_input(p: str, case: dict, directory: Path) -> Path:
    """The input of the format `p`'s `case`: its fixture, or the file its `make` function of the
    format's tests/<m>_budget_inputs.py writes into `directory`."""
    if "input" in case:
        return paths.fixture(f"{p}/{case['input']}")
    module = builders(p)
    assert module is not None, f"{p} has no {paths.rel(paths.of(p).budget_inputs)}"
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


def test_each_case_names_one_input_and_only_its_members():
    """A case has its input, `input` or `make` and not both, the value of the limit it passes, and
    no member but those its tests read: a misspelled one would go unread."""
    wrong = {}
    for member, keys in CASE_MEMBERS.items():
        for (p, limit), case in cases(member).items():
            why = [f"no {k}" for k in sorted(keys - {"input", "make", "past"}) if k not in case]
            why += [f"{k}, not a member of a case" for k in sorted(set(case) - keys)]
            if ("input" in case) == ("make" in case):
                why.append("both input and make" if "input" in case else "neither input nor make")
            if why:
                wrong[f"{p}: {member}: {limit}"] = why
    assert wrong == {}


def test_each_builder_of_inputs_takes_the_directory_alone():
    """Each public function of a format's tests/<m>_budget_inputs.py is a builder a case may name
    (`make`): it takes the directory it writes into, and nothing else. A helper with other
    parameters is private (`_name`)."""
    wrong = {}
    for p in BUDGETS:
        module = builders(p)
        if module is None:
            continue
        for name, f in inspect.getmembers(module, inspect.isfunction):
            kinds = [q.kind for q in inspect.signature(f).parameters.values()]
            if f.__module__ == module.__name__ and not name.startswith("_") and kinds != [ONE]:
                wrong[f"{p}: {name}"] = str(inspect.signature(f))
    assert wrong == {}


def test_each_budget_has_an_input_past_its_default_or_says_why_not():
    """Each case has an input past its limit's default, a fixture or a builder's, or an exemption
    that says why it has none: the case's own input, within the defaults, shows only that a lowered
    limit refuses, not that a raised one reads further."""
    wrong = {}
    for member in CASE_MEMBERS:
        for (p, limit), case in cases(member).items():
            past = case.get("past")
            formed = isinstance(past, dict) and len(past) == 1 and set(past) <= PAST_MEMBERS
            if not formed or not all(isinstance(v, str) and v.strip() for v in past.values()):
                wrong[f"{p}: {member}: {limit}"] = past
    assert wrong == {}


def test_each_make_names_a_builder_of_its_format():
    """A case's `make`, and its input past the default's, is a public function defined in its format's
    tests/<m>_budget_inputs.py (not one it imports)."""
    named = {(p, case["make"]) for member in CASE_MEMBERS for (p, _), case in cases(member).items() if "make" in case}
    named |= {(p, past_of(case)["make"]) for member in CASE_MEMBERS for (p, _), case in cases(member).items()
              if isinstance(past_of(case).get("make"), str)}

    def defined(p: str, name: str) -> bool:
        module, f = builders(p), getattr(builders(p), name, None)
        return module is not None and inspect.isfunction(f) and f.__module__ == module.__name__

    missing = sorted((p, name) for p, name in named if not defined(p, name) or name.startswith("_"))
    assert missing == []


# the Rust source of the formats' detectors, and of the chooser that asks them
FORMATS_SOURCE = paths.ROOT / "rust/refkv-core/src/formats"
CHOOSER = paths.ROOT / "rust/refkv-core/src/run/choose.rs"
# a function that returns a detector's claim, `crate::formats::Claim`, by that name or a path to it
# (the type a store's refinement returns is another, and returns `Res<Claim>`)
CLAIMS = re.compile(r"\bfn (\w+)\b[^{;]*-> (?:[\w:]+::)?Claim\b[^{;]*\{")


def body(text: str, start: int) -> str:
    """The text of a block whose `{` ends just before `start`, up to its matching `}`."""
    depth = 1
    for at in range(start, len(text)):
        depth += {"{": 1, "}": -1}.get(text[at], 0)
        if depth == 0:
            return text[start:at]
    raise ValueError("a block with no end")


def detectors_that_ask() -> dict[str, int]:
    """Each function of the formats' Rust source that returns a detector's claim and may ask for
    reads, by `<file>:<name>`, and how many times it says `Claim::Need(`: the most rounds it asks
    for, as each asks for a range its guard reads, and is passed once the range is held."""
    asking = {}
    for path in sorted(FORMATS_SOURCE.rglob("*.rs")):
        text = path.read_text()
        for m in CLAIMS.finditer(text):
            n = body(text, m.end()).count("Claim::Need(")
            if n:
                asking[f"{path.relative_to(paths.ROOT)}:{m.group(1)}"] = n
    return asking


def test_the_choose_rounds_exemption_counts_the_detectors_that_ask_for_reads():
    """An exemption of `choose_rounds` (no file's choice passes its default) states how many detectors
    may ask for reads, the most rounds each asks for, and their product, the most a choice takes as
    the chooser asks each in turn, less than the default: each as the formats' Rust source and the
    chooser's (`MAX_ROUNDS`) have them."""
    exempt = [past_of(case)["exempt"] for member in CASE_MEMBERS for (_, limit), case in cases(member).items()
              if limit == "choose_rounds" and "exempt" in past_of(case)]
    asking = detectors_that_ask()
    assert asking, "no detector asks for reads"
    rounds = re.search(r"pub const MAX_ROUNDS: u64 = (\d+);", CHOOSER.read_text())
    assert rounds, "the chooser states no MAX_ROUNDS"
    default = int(rounds[1])
    for why in exempt:
        numbers = [re.search(rx, why) for rx in (r"(\d+) detectors", r"at most (\d+) rounds each",
                                                 r"more than (\d+) rounds", r"the default (\d+)")]
        assert all(numbers), why
        detectors, each, most, stated = (int(n[1]) for n in numbers if n)
        assert (detectors, each) == (len(asking), max(asking.values())), asking
        assert most == detectors * each < default == stated, why


# a source file an exemption names at a line, `<path>.rs:<line>`, and a power of two it states
CITED = re.compile(r"\b(rust/[\w/-]+\.rs):(\d+)\b")
POWER = re.compile(r"\b2\^(\d+)\b")


def test_each_line_an_exemption_names_holds_each_power_it_states():
    """An exemption that names a line of refkv's source for a limit's default (`<path>.rs:<line>`)
    states a default there: each power of two it states, `2^<k>`, is `1 << <k>` (or `1u64 << <k>`) at
    that line or the three after it."""
    wrong = {}
    for member in CASE_MEMBERS:
        for (p, limit), case in cases(member).items():
            why = past_of(case).get("exempt", "")
            for path, line in CITED.findall(why):
                lines = (paths.ROOT / path).read_text().splitlines()[int(line) - 1 : int(line) + 3]
                missing = [k for k in POWER.findall(why) if not re.search(rf"\b1(u64)? << {k}\b", "\n".join(lines))]
                if not lines or missing:
                    wrong[f"{p}: {limit}: {path}:{line}"] = missing or "no such line"
    assert wrong == {}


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
    layouts, described = {limit for _, limit in LAYOUT_CASES}, {limit for _, limit in DESCRIBED_CASES}
    assert limits | tables | layouts | described == set(_core.LIMITS) - IR
    assert not limits & tables
    assert not (limits | tables) & layouts
    assert not (limits | tables | layouts) & described
    assert set(_core.LIMITS) - IR, "no format names a budget"


def test_a_format_table_names_its_own_profiles_limits():
    """A format's table of budgets names its own profile's limits and refkv's, and those of the
    container whose parser reads its files (its registry entry's `chosen_by`, whose limits bound that
    parser's reads of them), no other profile's."""

    def own(p: str) -> set[str]:
        chosen_by = json.loads(paths.of(p).profile.read_text())["chosen_by"]
        return {paths.module(q) for q in (p, chosen_by) if q is not None}

    others = {(p, limit) for p, limit in [*CASES, *DESCRIBED_CASES, *TABLE_CASES, *LAYOUT_CASES]
              if "." in limit and paths.module(limit.partition(".")[0]) not in own(p)}
    assert others == set()


def described(path, **options) -> tuple:
    """The stored arrays of the description in full of `path`, and their units."""
    with read(path, **options) as parsed:
        stored = parsed.ir.stored_arrays()
        return stored, [parsed.ir.units(i) for i in range(len(stored.arrays))]


def ran(member: str, limit: str, case: dict, path: Path, **options) -> object:
    """What a case of the table's `member`, of the limit `limit`, reads of `path`: its output, its
    description in full, the parse result's table of the limit's name, or the store its layout
    writes."""
    if member == "limits":
        return output(path, **options)
    if member == "described":
        return described(path, **options)
    if member == "layouts":
        return dict(zarrify(str(path), layout=Layout(case["layout"]), **options).mapping)
    pa = pytest.importorskip("pyarrow")
    return pa.table(getattr(read(str(path), **options), limit)())


# each case with an input past its limit's default, by (member, format, limit)
PAST = sorted((member, p, limit) for member in CASE_MEMBERS for (p, limit), case in cases(member).items()
              if not {"input", "make"}.isdisjoint(past_of(case)))


@pytest.mark.parametrize("past", PAST, ids="/".join)
def test_an_input_past_a_limits_default_refuses_and_raised_reads(tmp_path, past):
    """The case's input past its limit's default refuses at the defaults, `BudgetExceeded` naming the
    limit (and stating the default, for a format's), and reads with the limit raised: a fixed bound
    left under the budget (`budget.min(CAP)`) would refuse it raised."""
    member, p, limit = past
    case = cases(member)[(p, limit)]
    path = case_input(p, case["past"], tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        ran(member, limit, case, path)
    assert e.value.limit == limit, str(e.value)
    most = default(limit)
    assert most is None or stated(str(e.value), most), str(e.value)
    ran(member, limit, case, path, limits={limit: 2**62})


@pytest.mark.parametrize("case", sorted(CASES), ids="/".join)
def test_a_format_limit_passed_is_an_error_and_raised_reads_in_full(tmp_path, case):
    """At the case's value the input passes the limit, `BudgetExceeded` naming it and stating that
    value; raised, the input's output is the one it has at the defaults."""
    p, limit = case
    low = CASES[case]["value"]
    path = case_input(p, CASES[case], tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        output(path, limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert output(path, limits={limit: 2**62}) == output(path)


@pytest.mark.parametrize("case", sorted(c for c in CASES if c[1] == "choose_rounds"), ids="/".join)
def test_a_choice_refused_carries_what_the_chooser_read(tmp_path, case):
    """Choosing a file's profile reads within the caller's limits (spec/zarrify.md §1.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): an input whose choice passes
    `choose_rounds` is refused with what the chooser read (`Rejected.reads`), its first read of the
    file's first 552 bytes at least."""
    p, limit = case
    path = case_input(p, CASES[case], tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        output(path, limits={limit: CASES[case]["value"]})
    assert e.value.reads is not None
    assert e.value.reads["requests"] >= 1
    assert e.value.reads["bytes"] >= min(552, path.stat().st_size)


@pytest.mark.parametrize("case", sorted(DESCRIBED_CASES), ids="/".join)
def test_a_limit_described_in_full_passed_is_an_error_and_raised_reads_in_full(tmp_path, case):
    """At the case's value the description in full passes the limit, `BudgetExceeded` naming it and
    stating that value; raised, its stored arrays and their units are those it has at the
    defaults."""
    p, limit = case
    low = DESCRIBED_CASES[case]["value"]
    path = case_input(p, DESCRIBED_CASES[case], tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        described(path, limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert described(path, limits={limit: 2**62}) == described(path)


@pytest.mark.parametrize("case", sorted(LAYOUT_CASES), ids="/".join)
def test_a_layout_limit_passed_is_an_error_and_raised_writes_in_full(tmp_path, case):
    """At the case's value the layout's presentation passes the limit, `BudgetExceeded` naming it and
    stating that value, not the layout's own rejection; raised, the store is the one it is at the
    defaults."""
    p, limit = case
    low, layout = LAYOUT_CASES[case]["value"], Layout(LAYOUT_CASES[case]["layout"])
    path = str(case_input(p, LAYOUT_CASES[case], tmp_path))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(path, layout=layout, limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    written = zarrify(path, layout=layout, limits={limit: 2**62}).mapping
    assert dict(written) == dict(zarrify(path, layout=layout).mapping)


@pytest.mark.parametrize("case", sorted(TABLE_CASES), ids="/".join)
def test_a_table_limit_passed_is_an_error_and_raised_reads_in_full(tmp_path, case):
    """At the case's value the parse result's table passes the limit, `BudgetExceeded` naming it and
    stating that value; raised, the table is the one it is at the defaults."""
    pa = pytest.importorskip("pyarrow")
    p, limit = case
    low = TABLE_CASES[case]["value"]
    path = str(case_input(p, TABLE_CASES[case], tmp_path))

    def table(**opts):
        return pa.table(getattr(read(path, **opts), limit)())

    with pytest.raises(BudgetExceeded) as e:
        table(limits={limit: low})
    assert e.value.limit == limit
    assert states(e.value, low), str(e.value)
    assert table(limits={limit: 2**62}).equals(table())
