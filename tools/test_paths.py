import dataclasses

import paths
import pytest


def test_paths():
    # every kind is a member of Format, and every format's registry entry is where its template says
    assert [f.name for f in dataclasses.fields(paths.Format)] == ["name", *paths.TEMPLATES]
    assert paths.names()
    assert all(paths.of(p).profile.is_file() for p in paths.names())
    tiff, ome = paths.of("tiff"), paths.of("ome-zarr")
    assert paths.rel(tiff.spec) == "spec/zarrify/tiff.md"
    assert paths.rel(ome.corpus) == "conformance/zarrify/corpus_ome_zarr.txt"
    assert paths.rel(ome.core) == "rust/refkv-core/src/formats/ome_zarr"
    assert paths.template("core", "*") == "rust/refkv-core/src/formats/*"
    # fixtures by key, and back
    assert paths.fixture("tiff/bilevel.tif") == tiff.fixtures / "bilevel.tif"
    assert paths.fixture("zarr2") == paths.of("zarr2").fixtures
    assert paths.fixture_key(paths.fixture("dicom_series/a/b")) == "dicom_series/a/b"
    assert "dicom_series" in paths.fixture_dirs()
    assert "generators" not in paths.fixture_dirs()
    # a path's owner: the most specific kind, and only a known format or fixture directory
    assert paths.owner("spec/zarrify/ome-zarr/stored-arrays.md") == ("stored_arrays", "ome-zarr")
    assert paths.owner("spec/zarrify/changes/tiff/x.md") == ("changes", "tiff")
    assert paths.owner("rust/refkv-core/src/formats/ome_zarr/mod.rs") == ("core", "ome-zarr")
    assert paths.owner("conformance/outputs/manifests/dicom_series.jsonl") == ("manifest", "dicom_series")
    assert paths.owner("spec/zarrify/changes/zarrify/x.md") is None
    assert paths.owner("spec/zarrify.md") is None
    assert paths.owner("spec/zarrify/tiff.md", kinds=("docs",)) is None
    # each existing file of a kind, by name, through `{p}` or `{m}`
    assert paths.each("corpus")["ome-zarr"] == ome.corpus
    assert paths.each("core")["ome-zarr"] == ome.core
    assert "dicom_series" in paths.each("manifest")
    assert set(paths.each("profile")) == set(paths.names())
    # paths.json is the templates and shared locations, as `just profiles` writes it
    assert paths.PATHS_JSON.read_text(encoding="utf-8") == paths.as_json()


def test_fixture_key_outside_the_fixtures():
    with pytest.raises(ValueError, match="not under a fixture directory"):
        paths.fixture_key(paths.ROOT / "spec" / "zarrify.md")


def test_unknown_kind():
    with pytest.raises(KeyError):
        paths.template("nothing", "tiff")


def test_main(capsys: pytest.CaptureFixture[str]):
    assert paths.main(["paths.py", "corpus", "ome-zarr"]) == 0
    assert paths.main(["paths.py", "manifests"]) == 0
    assert capsys.readouterr().out == "conformance/zarrify/corpus_ome_zarr.txt\nconformance/outputs/manifests\n"


def test_main_usage(capsys: pytest.CaptureFixture[str]):
    assert paths.main(["paths.py", "nothing"]) == 2
    assert "usage:" in capsys.readouterr().err
