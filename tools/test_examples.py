"""tools/examples.py: what it runs, and what fails the run."""

import os
import time
from pathlib import Path

import examples
import paths
import pytest

SCRIPT = """# /// script
# dependencies = ["refkv[zarr,images]>=0.2.0", "matplotlib"]
# ///
"""
WHEEL = Path("/w/x.whl")


@pytest.fixture
def example(tmp_path) -> Path:
    path = tmp_path / "e.py"
    path.write_text(SCRIPT)
    return path


def fake_uv(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, body: str) -> None:
    """A `uv` first on PATH that runs `body`, a shell's, whose $5 is the example."""
    uv = tmp_path / "bin" / "uv"
    uv.parent.mkdir(exist_ok=True)
    uv.write_text(f"#!/bin/sh\n{body}\n")
    uv.chmod(0o755)
    monkeypatch.setenv("PATH", f"{uv.parent}:{os.environ['PATH']}")


def test_run(tmp_path, monkeypatch, capfd, example):
    """The status of uv's run of the example with the wheel, its error in the log; it is ended with its children
    at the limit, and a child that outlives it is ended and not waited for."""
    fake_uv(tmp_path, monkeypatch, 'echo "$@" >&2; echo "Error: last" >&2; exit 3')
    assert examples.run(example, WHEEL, tmp_path) == 3
    asked = f"run --with refkv[zarr,images] @ {WHEEL.as_uri()} --script {example}"
    assert capfd.readouterr().err == f"{asked}\nError: last\n"
    monkeypatch.setattr(examples, "TIMEOUT", 2)
    late = tmp_path / "late"
    for end, want in (("wait", None), ("exit 0", 0)):
        fake_uv(tmp_path, monkeypatch, f"(sleep 4; touch {late}) & {end}")
        assert examples.run(example, WHEEL, tmp_path) == want
        time.sleep(4.5)
        assert not late.exists(), end


def test_verdict(tmp_path, monkeypatch, example):
    """One that passes, at once or the second time; one that fails twice; and one past its limit, not run again."""
    cases = [
        ([0], ("ok", "")),
        ([1, 0], ("retried", "its first run ended with status 1, its second passed")),
        ([1, 2], ("failed", "it ended with status 1, then with status 2")),
        ([1, None], ("failed", "it ended with status 1, then ran past 420 s")),
        ([None], ("failed", "it ran past 420 s")),
    ]
    for statuses, want in cases:
        left = iter(statuses)
        monkeypatch.setattr(examples, "run", lambda *_a, left=left: next(left))
        assert examples.verdict(example, WHEEL, tmp_path) == want
        assert list(left) == []


def test_main(tmp_path, monkeypatch, capsys):
    """Every example is run, whatever becomes of another; one that fails fails the run, and one that is retried
    does not; both are annotated."""
    docs = {name: tmp_path / name for name in ("a", "b", "c")}
    for d in docs.values():
        d.mkdir()
        (d / "example.py").write_text(SCRIPT)
    answers: dict[str, tuple[str, str]] = {"a": ("ok", ""), "b": ("retried", "why"), "c": ("ok", "")}

    def verdict(example: Path, _wheel: Path, _out: Path) -> tuple[str, str]:
        return answers[example.parent.name]

    monkeypatch.setattr(examples.paths, "each", lambda _kind: docs)
    monkeypatch.setattr(examples, "build", lambda d: d / "w.whl")
    monkeypatch.setattr(examples, "verdict", verdict)
    monkeypatch.setenv("GITHUB_ACTIONS", "true")
    assert examples.main([str(tmp_path / "out")]) == 0
    said = capsys.readouterr().out
    assert "ok: 2\nretried: 1\nfailed: 0\nretried: b: why\n" in said
    assert "::warning title=The b example retried::why" in said
    answers["a"] = ("failed", "twice")
    del answers["b"]  # its verdict raises KeyError
    assert examples.main([str(tmp_path / "out")]) == 1
    said = capsys.readouterr().out
    assert "ok: 1\nretried: 0\nfailed: 2\nfailed: a: twice\nfailed: b: KeyError: 'b'\n" in said
    assert "::error title=The a example failed::twice" in said


def test_requirement():
    """The wheel's refkv, with the header's extras, for every example."""
    wheel = Path("/w/refkv-0.0.0-cp312-abi3-linux.whl")
    assert examples.requirement(SCRIPT, wheel) == f"refkv[zarr,images] @ {wheel.as_uri()}"
    assert examples.requirement('# dependencies = ["refkv"]\n', wheel) == f"refkv @ {wheel.as_uri()}"
    for docs in paths.each("docs").values():
        if (docs / "example.py").is_file():
            assert wheel.as_uri() in examples.requirement((docs / "example.py").read_text(encoding="utf-8"), wheel)


def test_a_script_without_refkv():
    with pytest.raises(ValueError, match="does not name refkv"):
        examples.requirement("# dependencies = []\n", Path("/w/x.whl"))
