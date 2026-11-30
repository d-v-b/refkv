"""python/tools/registry.py: the profile registry, staged in python/formats/ for the sdist."""

import importlib.util
from pathlib import Path

import pytest

_spec = importlib.util.spec_from_file_location(
    "refkv_registry_script", Path(__file__).resolve().parents[1] / "tools" / "registry.py")
assert _spec is not None
assert _spec.loader is not None
registry = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(registry)


def test_stage_copies_every_entry_and_nothing_else(tmp_path, monkeypatch):
    source, staged = tmp_path / "formats", tmp_path / "python" / "formats"
    for name in ("mrc", "mrc-dataset"):
        (source / name).mkdir(parents=True)
        (source / name / "profile.json").write_text(f'{{"name": "{name}"}}', encoding="utf-8")
    (source / "mrc" / "notes.md").write_text("not the registry", encoding="utf-8")
    (staged / "gone").mkdir(parents=True)  # a format removed since the last stage
    (staged / "gone" / "profile.json").write_text('{"name": "gone"}', encoding="utf-8")
    monkeypatch.setattr(registry, "REGISTRY", source)
    monkeypatch.setattr(registry, "STAGED", staged)
    assert registry.stage() == 2
    assert sorted(p.relative_to(staged).as_posix() for p in staged.rglob("*") if p.is_file()) == [
        "mrc-dataset/profile.json", "mrc/profile.json"]
    assert (staged / "mrc" / "profile.json").read_text(encoding="utf-8") == '{"name": "mrc"}'


def test_stage_refuses_an_empty_registry(tmp_path, monkeypatch):
    monkeypatch.setattr(registry, "REGISTRY", tmp_path / "formats")
    monkeypatch.setattr(registry, "STAGED", tmp_path / "python" / "formats")
    with pytest.raises(SystemExit, match="no registry entry"):
        registry.stage()
