"""tools/digest.py: one format's manifests alone (`--format`)."""

import argparse
from pathlib import Path
from types import SimpleNamespace

import digest
import pytest

# a format with inputs, its group of inputs, another format, and a manifest whose inputs are gone
FORMATS = ["a", "a_group", "b", "gone"]


@pytest.fixture
def repository(tmp_path, monkeypatch):
    """A repository whose inputs' records and manifests are small: `a/x`, its group's `a_group/y` and
    `b/z`, and the manifests of all and of `gone`, which has no input."""
    manifests = {p: tmp_path / f"{p}.jsonl" for p in FORMATS}
    for p, path in manifests.items():
        path.write_text(f"committed {p}\n")
    monkeypatch.setattr(digest, "paths", SimpleNamespace(
        GROUPS={"a_group": ("a", "g")},
        each=lambda kind: {"manifest": {p: f for p, f in manifests.items() if f.exists()}}[kind],
        of=lambda p: SimpleNamespace(manifest=manifests[p]),
    ))
    monkeypatch.setattr(digest.corpus, "inputs", lambda: ["a/x", "a_group/y", "b/z"])
    monkeypatch.setattr(digest, "record", lambda name: {"input": name, "plain": {"error": "E"}, "checksums": "plain"})
    return manifests


def update(format_: str | None) -> int:
    return digest.run(argparse.Namespace(keys=None, update=True, format=format_, jobs=1), "")


def contents(manifests: dict[str, Path]) -> dict[str, str | None]:
    return {p: f.read_text() if f.exists() else None for p, f in manifests.items()}


def test_update_writes_the_formats_own_manifests(repository):
    """With `--format`, the format's and its groups' manifests are written, and none other is
    touched; without, every manifest is, and the one without inputs is deleted."""
    untouched = {p: f"committed {p}\n" for p in FORMATS}
    rec = {p: f'{{"checksums": "plain", "input": "{p}/{n}", "plain": {{"error": "E"}}}}\n'
           for p, n in (("a", "x"), ("a_group", "y"), ("b", "z"))}
    for format_, want in (("a", untouched | {"a": rec["a"], "a_group": rec["a_group"]}),
                          ("b", untouched | {"a": rec["a"], "a_group": rec["a_group"], "b": rec["b"]}),
                          ("gone", {**rec, "gone": None}),
                          (None, {**rec, "gone": None})):
        assert update(format_) == 0
        assert contents(repository) == want, format_


def test_a_format_without_inputs_or_manifest(repository, capsys):
    before = contents(repository)
    assert update("none") == 2
    assert "none has no inputs and no manifest" in capsys.readouterr().err
    assert contents(repository) == before
