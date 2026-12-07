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
around when its budgets replaced them, each a text its file had while the bound read around: none
is left. The inputs past each budget, at its default and raised, are the cases of those tables
(python/tests/ir/test_format_budgets.py) and of the formats' own tests."""

import json

import paths
from ir_helpers import budget_tables

ROOT = paths.ROOT
CORE = ROOT / "rust" / "refkv-core" / "src"
PYTHON = ROOT / "python" / "src" / "refkv"

# what a limit of a source model's `fixed` is, a limit no caller sets (rust/refkv-core/src/rules.rs)
FIXED_KINDS = {"spec", "output", "design"}

# the words a bound that reads around is stated with, in code and in the documents
PHRASE = "whatever the caller"

# each marker of a bound that read around, by format: (file, text, the bound)
MARKERS = [(p, m["file"], m["text"], m["bound"]) for p, b in budget_tables().items() for m in b.get("read_around", [])]


def test_the_spec_lists_no_bound_read_around():
    """spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits> has
    no "Bounds read around": no bound is one."""
    assert "Bounds read around" not in (ROOT / "spec" / "zarrify.md").read_text()


def test_no_marker_of_a_bound_read_around_is_left():
    """None of the markers the formats' tables of budgets record is in its file, each file there."""
    assert MARKERS
    missing = sorted({file for _, file, _, _ in MARKERS if not (ROOT / file).is_file()})
    assert missing == []
    left = [f"{p}: {file}: {text!r} ({bound})" for p, file, text, bound in MARKERS if text in (ROOT / file).read_text()]
    assert left == []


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
            n not in fixed or fixed[n].get("kind") not in FIXED_KINDS or not fixed[n].get("why"))]
        if left:
            wrong[path.parent.name] = left
    assert wrong == {}
