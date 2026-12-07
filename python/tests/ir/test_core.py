"""The IR core through its Python bindings: the root and the names' invariants, a run that defers
its projection, and an output's ETag pin."""

import json
from typing import override

import paths
import pytest

from refkv import _core, _sync
from refkv.host.planner import FileTransport, drive, new_run, open_transport
from refkv.host.runs import parse_async
from refkv.ir.output import from_rust


def table(**edit):
    """A 30-byte source as a stored table (the Rust IR): the root, `a` (a value of 10
    bytes) and `gaps/10` (a gap of 20); `edit` replaces columns."""
    cols = {"size": 30, "kind": [0, 1, 5], "parent": [-1, 0, 0], "start": [0, 0, 10], "len": [30, 10, 20],
                "space": [0, 0, 0], "runs": [], "targets": [], "name": ["", "a", "gaps/"], "nidx": [None, None, 10]}
    cols.update(edit)
    return _core.Ir.from_table(**cols)


def test_the_root_spans_the_source_and_every_path_is_its_own():
    """The root (element 0) is a struct named "" with no index spanning the source,
    whose path is ""; full names differ among siblings, and none is another's followed
    by "/" (design/IR.md §1
    <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements>): siblings sharing a
    prefix, names holding "/", an empty
    name with an index, one name under two parents, a run's members."""
    ir = table(
        size=12,
        kind=[0, 1, 1, 0, 1, 1, 0, 1, 1, 1],
        parent=[-1, 0, 0, 0, 3, 3, 0, 6, 0, 0],
        start=[0, 0, 1, 2, 2, 3, 0, 4, 5, 9],
        len=[12, 1, 1, 2, 1, 1, 0, 1, 1, 3],
        space=[0] * 10,
        runs=[(8, 4, 1)],
        name=["", "a", "ab", "tags/", "entry", "a", "frames", "", "t", "t"],
        nidx=[None, None, None, 256, None, None, None, 0, 0, 4],
    )
    ir.check()
    assert ir.path(0) == ""
    assert ir.name(0) == ""
    assert ir.nidx(0) is None
    assert ir.extent(0) == (0, 12)
    assert [ir.path(i) for i in (4, 5, 7, 8, 9)] == ["tags/256/entry", "tags/256/a", "frames/0", "t0", "t4"]


def test_a_check_past_the_records_budget_is_a_budget_error():
    """An IR whose runs expand past its limit of records is checked as past that budget:
    `BudgetExceeded` naming `records`, which the caller raises, not a Violation."""
    with pytest.raises(_core.BudgetExceeded) as e:
        table(runs=[(1, 2**23, 0)]).check()
    assert e.value.limit == "records"


def test_a_named_root_is_a_violation():
    with pytest.raises(_core.Violation, match=r'^the root \(element 0\) is named "r", not ""$'):
        table(name=["r", "a", "gaps/"]).check()


def test_a_root_with_an_index_is_a_violation():
    with pytest.raises(_core.Violation, match=r"^the root \(element 0\) has the name index 0$"):
        table(nidx=[0, None, 10]).check()


def test_a_root_that_does_not_span_the_source_is_a_violation():
    with pytest.raises(_core.Violation, match=r"^the root's extent is \(0, 0\), not \(0, 30\)"):
        table(len=[0, 10, 20]).check()


def test_an_empty_full_name_is_a_violation():
    with pytest.raises(_core.Violation, match=r'^element 1 \(value ""\) has an empty full name$'):
        table(name=["", "", "gaps/"]).check()


def test_siblings_of_one_path_are_a_violation():
    with pytest.raises(_core.Violation, match=r'have one path, "a"$'):
        table(name=["", "a", "a"], nidx=[None, None, None]).check()


def test_a_full_name_that_continues_a_siblings_with_a_slash_is_a_violation():
    with pytest.raises(_core.Violation, match=r'^the full name "a/0" of element 2'):
        table(name=["", "a", "a/"], nidx=[None, None, 0]).check()


def test_a_run_that_defers_its_projection_reads_for_an_output_only_once_asked():
    """A run told to leave the built-in projection's reads out is done with its IR whole, and has
    read nothing for an output; asked for them, it reads them and projects what a run that read
    them itself outputs, as often as asked and with other options."""
    path = str(paths.of("tiff").fixtures / "edge_aperio_position.tif")  # its omero windows sample a chunk
    transport = open_transport(path, None)
    whole = new_run("tiff", transport)
    drive(whole, transport)

    run = new_run("tiff", transport)
    run.defer_projection()
    drive(run, transport)
    asked = json.loads(run.stats())["ranges"]
    ir = run.ir()
    assert len(ir) > 0
    # a host's misuse of the run is a failure of refkv's, not a rejection of the input
    with pytest.raises(_core.Failed, match="has not read what its projection copies"):
        run.project("u")

    run.begin_projection()
    assert run.poll()  # the reads are asked for, and the host stops before answering them
    run.begin_projection()  # asked again, the batch begins again
    drive(run, transport)
    assert json.loads(run.stats())["ranges"] > json.loads(whole.stats())["ranges"] > asked

    def parts(out):
        summary = {k: v for k, v in out.summary.items() if k != "planner"}  # the planner's model is timed
        return out.bytes_entries, out.refs, out.data, out.lazy, summary

    expected, expected_ir = whole.output("u")
    first = from_rust(run.project("u"))
    assert parts(first) == parts(from_rust(expected))
    assert parts(from_rust(run.project("u"))) == parts(first)
    assert run.ir().digest() == ir.digest() == expected_ir.digest()


def test_an_outputs_own_reads_count_for_its_etag_pin():
    """The source's ETag is pinned when every response gave the same strong one, the responses
    to the reads an output alone makes among them: one of those answered without an ETag leaves
    the output no pin, though the parse's responses all gave one."""
    path = str(paths.of("tiff").fixtures / "edge_aperio_position.tif")  # its omero windows sample a chunk

    class Tagged(FileTransport):
        """A file whose reads give a strong ETag, up to its `strong`th."""

        def __init__(self, strong: float) -> None:
            super().__init__(path)
            self.fetches = 0
            self.etag = lambda: '"a"' if self.fetches <= strong else None

        @override
        def fetch(self, spans):
            self.fetches += 1
            return super().fetch(spans)

    always = Tagged(float("inf"))
    parsed = _sync.run(parse_async(path, transport=always))
    parse_fetches = always.fetches
    assert parsed.etag == '"a"'
    assert _sync.run(parsed.output_async()).etag == '"a"'
    assert always.fetches > parse_fetches

    parsed = _sync.run(parse_async(path, transport=Tagged(parse_fetches)))
    assert _sync.run(parsed.output_async()).etag is None
    named = _sync.run(parse_async(path, "https://example.invalid/a.tif", transport=Tagged(float("inf"))))
    assert _sync.run(named.output_async()).etag is None  # the output names another URL than the one read

