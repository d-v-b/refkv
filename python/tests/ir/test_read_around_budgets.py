"""No bound reads around: each resource bound an input can pass is a budget, which refuses the input
past it, naming the limit (`BudgetExceeded`), and an input read with that limit raised reads in full
(spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>). No
bound's value changes how an input is parsed or described: a part is never marked unread, left out,
held as bytes in place of its decoding, or set aside, nor a walk stopped or a link not followed, to
stay within one.

The checks below name no format. Each limit of a source model is a budget, which the caller sets,
or fixed, with what else it is (`fixed`: the format's own specification's, an output rule, or how
refkv reads or lays out its output). The spec has no list of bounds read around, and no code or
document says a bound holds whatever the caller's limits. A format's table of budgets
(formats/<p>/tests/budgets.json) records, under `read_around`, the markers of the bounds that read
around when its budgets replaced them, each `{"file", "text", "bound", "was"}`: a text its file had
at the commit before the change (`BASE`), the limit that bounds it now (a budget of the format's, a
limit of refkv's own, or a `fixed` limit of the format's), and what it read around. None is left.
The inputs past each budget, at its default and raised, are the cases of those tables
(python/tests/ir/test_format_budgets.py) and of the formats' own tests.

What these checks do not prove. They guard the spellings recorded, not the class of bug: a bound
that reads around under a new name, a constant of the Rust code no source model lists, or a literal
in place of one, is invisible to them, and a limit's `fixed` kind is what its model declares, which
no check here verifies. The test that a budget reads further when raised is
python/tests/ir/test_format_budgets.py's, over each case's input past the budget's default."""

import json
import shutil
import subprocess

import paths
import pytest
from ir_helpers import budget_tables

from refkv import _core

ROOT = paths.ROOT
CORE = ROOT / "rust" / "refkv-core" / "src"
PYTHON = ROOT / "python" / "src" / "refkv"

# the commit each marker's text is of: PR 2a's last, before the bounds that read around became budgets
# (a commit of its branch: once PR 2a is merged, the commit on main before this change takes its place)
BASE = "752d70049"

# the members of a marker
MARKER = {"file", "text", "bound", "was"}

# the words a bound that reads around is stated with, in code and in the documents
PHRASE = "whatever the caller"

# each marker of a bound that read around, by format
MARKERS = [(p, m) for p, b in budget_tables().items() for m in b.get("read_around", [])]


def own_limits(p: str) -> set[str]:
    """The limits a marker of the format `p` may name: refkv's own, its profile's budgets and those of
    the container whose parser reads its files (its registry entry's `chosen_by`), and its source
    model's `fixed` limits, `<profile>.<key>`."""
    chosen_by = json.loads(paths.of(p).profile.read_text())["chosen_by"]
    profiles = {paths.module(q) for q in (p, chosen_by) if q is not None}
    names = {n for n in _core.LIMITS if "." not in n or paths.module(n.partition(".")[0]) in profiles}
    model = json.loads(paths.of(p).source_model.read_text()) if paths.of(p).source_model.is_file() else {}
    return names | {f"{paths.module(p)}.{k}" for k in model.get("fixed", {})}


def test_the_spec_lists_no_bound_read_around():
    """spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits> has
    no "Bounds read around": no bound is one."""
    assert "Bounds read around" not in (ROOT / "spec" / "zarrify.md").read_text()


def test_no_marker_of_a_bound_read_around_is_left():
    """None of the markers the formats' tables of budgets record is in its file, each file there."""
    assert MARKERS
    missing = sorted({m["file"] for _, m in MARKERS if not (ROOT / m["file"]).is_file()})
    assert missing == []
    left = [f"{p}: {m['file']}: {m['text']!r} ({m['bound']})" for p, m in MARKERS
            if m["text"] in (ROOT / m["file"]).read_text()]
    assert left == []


def test_each_marker_names_the_limit_that_bounds_it_now():
    """A marker has its members alone, and its `bound` is a limit of its format's (a budget, refkv's
    own, or a `fixed` limit of its source model): a misspelled one is no limit."""
    wrong = {f"{p}: {m.get('text')!r}": sorted(set(m) ^ MARKER) for p, m in MARKERS if set(m) != MARKER}
    assert wrong == {}
    unbound = [f"{p}: {m['text']!r}: {m['bound']}" for p, m in MARKERS if m["bound"] not in own_limits(p)]
    assert unbound == []


def test_each_marker_was_in_its_file_before_the_change():
    """Each marker's text was in its file at `BASE`: a mistyped one, which no file ever had, would
    pass the test that none is left. Skipped without git or the commit: in a source archive, in a
    shallow clone (CI's pytest jobs check out one commit), and wherever `BASE` is no longer
    reachable, so it guards the markers where a full history is checked out."""
    git = shutil.which("git")
    if git is None:
        pytest.skip("no git")
    shown: dict[str, str | None] = {}
    for _, m in MARKERS:
        if m["file"] not in shown:
            show = [git, "-C", str(ROOT), "show", f"{BASE}:{m['file']}"]
            r = subprocess.run(show, check=False, capture_output=True, text=True)
            shown[m["file"]] = r.stdout if r.returncode == 0 else None
    if all(v is None for v in shown.values()):
        pytest.skip(f"the commit {BASE} is not in this checkout")
    absent = [f"{p}: {m['file']}: {m['text']!r}" for p, m in MARKERS if m["text"] not in (shown[m["file"]] or "")]
    assert absent == []


def test_no_code_or_document_states_a_bound_read_around():
    """No source of the core or of Python, and no format's or spec's document, says a bound holds
    "whatever the caller's" limits (the change notes, a record of what was, aside)."""
    places = [*CORE.rglob("*.rs"), *PYTHON.rglob("*.py"), *(ROOT / "formats").glob("*/*.md"),
              *(ROOT / "spec").glob("*.md")]
    found = sorted(str(p.relative_to(ROOT)) for p in places if PHRASE in p.read_text())
    assert found == []


def test_each_limit_of_a_source_model_is_a_budget_or_fixed():
    """Each limit of every source model (rust/refkv-core/src/formats/<m>/schema.json) is a budget,
    under `budgets`, or fixed, under `fixed`, of a kind and with why: none is left that reads
    around."""
    wrong = {}
    for path in sorted((CORE / "formats").glob("*/schema.json")):
        model = json.loads(path.read_text())
        budgets, fixed = model.get("budgets", {}), model.get("fixed", {})
        left = [n for n in model.get("limits", {}) if n not in budgets and (
            n not in fixed or fixed[n].get("kind") not in _core.FIXED_KINDS or not fixed[n].get("why"))]
        if left:
            wrong[path.parent.name] = left
    assert wrong == {}
