import dataclasses
import sys

import paths
import pytest
import source_metadata


def test_of():
    """A format's module is run once, and another format's module reads its fragments through it."""
    mp3 = source_metadata.of("mp3")
    assert source_metadata.of("mp3") is mp3
    assert sys.modules["source_metadata.mp3"] is mp3
    assert "anyOf" in mp3.SCHEMA
    assert source_metadata.of("flac").ID3V2 is mp3.ID3V2
    assert source_metadata.of("mrc-dataset").SCHEMA["anyOf"][0]["properties"] is \
        source_metadata.of("mrc").SCHEMA["anyOf"][0]["properties"]


@pytest.fixture
def fake(tmp_path, monkeypatch):
    """Formats whose modules are the given texts, in tmp_path; their modules are left out of
    sys.modules after the test."""
    of = paths.of
    texts = {}

    def fake_of(p):
        if p not in texts:
            return of(p)
        (tmp_path / f"{p}.py").write_text(texts[p], encoding="utf-8")
        return dataclasses.replace(of(p), source_metadata=tmp_path / f"{p}.py")

    monkeypatch.setattr(paths, "of", fake_of)
    yield texts
    for p in texts:
        sys.modules.pop(f"source_metadata.{paths.module(p)}", None)


def test_a_cycle_of_modules_fails(fake):
    fake["cycle-a"] = 'import source_metadata\nsource_metadata.of("cycle-b")\n'
    fake["cycle-b"] = 'import source_metadata\nsource_metadata.of("cycle-a")\n'
    with pytest.raises(ImportError, match="a cycle of source-metadata modules"):
        source_metadata.of("cycle-a")
    assert not {"source_metadata.cycle_a", "source_metadata.cycle_b"} & sys.modules.keys()


def test_a_module_that_fails_is_not_kept(fake):
    fake["broken"] = 'raise ValueError("broken")\n'
    with pytest.raises(ValueError, match="broken"):
        source_metadata.of("broken")
    assert "source_metadata.broken" not in sys.modules
