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


def test_check_compares_the_formats_own_manifests(repository, capsys):
    """With `--format`, another format's manifest that is out of date is neither found nor read."""
    assert update("a") == 0
    repository["b"].write_bytes(b"\xff")  # no text: reading it would fail
    args = argparse.Namespace(keys=None, update=False, format="a", jobs=1)
    assert digest.run(args, "") == 0
    assert "2 inputs: every output is the manifest's" in capsys.readouterr().out
    repository["a"].write_text("")
    assert digest.run(args, "") == 1
    assert "a/x\n  not in the manifest" in capsys.readouterr().out
    repository["gone"].write_text('{"checksums": "plain", "input": "gone/w", "plain": {"error": "E"}}\n')
    args.format = "gone"
    assert digest.run(args, "") == 1
    assert "1 of 1 inputs differ" in capsys.readouterr().err


def test_main_passes_the_format_on(tmp_path, monkeypatch):
    """`main` runs on the format `--format` names, and on all without it."""
    ran = []
    monkeypatch.setattr(digest, "laid_out", lambda _top: None)
    monkeypatch.setattr(digest, "run", lambda args, _key: ran.append((args.format, args.update)) or 0)
    monkeypatch.chdir(tmp_path)  # `main` changes the directory
    for argv, want in ((["--update", "--format", "npy"], ("npy", True)), (["--format=npy"], ("npy", False)),
                       ([], (None, False))):
        monkeypatch.setattr("sys.argv", ["digest.py", *argv])
        assert digest.main() == 0
        assert ran.pop() == want


def test_main_refuses_a_format_that_is_none(monkeypatch, capsys):
    monkeypatch.setattr("sys.argv", ["digest.py", "--format", "no-format"])
    with pytest.raises(SystemExit) as e:
        digest.main()
    assert e.value.code == 2
    assert "invalid choice: 'no-format'" in capsys.readouterr().err


def test_main_refuses_keys_with_a_format(monkeypatch, capsys):
    monkeypatch.setattr("sys.argv", ["digest.py", "--format", "npy", "--keys", "npy/x.npy"])
    with pytest.raises(SystemExit) as e:
        digest.main()
    assert e.value.code == 2
    assert "--keys names an input" in capsys.readouterr().err


def test_a_format_without_inputs_or_manifest(repository, capsys):
    before = contents(repository)
    assert update("none") == 2
    assert "none has no inputs and no manifest" in capsys.readouterr().err
    assert contents(repository) == before
