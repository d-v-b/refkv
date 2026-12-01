import dataclasses
import json
import subprocess
from pathlib import Path

import paths
import pytest
from sphinx.util.matching import Matcher


def test_paths():
    # every kind is a member of Format, and every format's registry entry is where its template says
    assert [f.name for f in dataclasses.fields(paths.Format)] == ["name", *paths.TEMPLATES]
    assert paths.names()
    assert all(paths.of(p).profile.is_file() for p in paths.names())
    tiff, ome = paths.of("tiff"), paths.of("ome-zarr")
    assert paths.rel(tiff.spec) == "formats/tiff/spec.md"
    assert paths.rel(ome.corpus) == "formats/ome-zarr/conformance/corpus.txt"
    assert paths.rel(ome.core) == "rust/refkv-core/src/formats/ome_zarr"
    assert paths.rel(ome.python) == "python/src/refkv/formats/ome_zarr"
    assert paths.template("core", "*") == "rust/refkv-core/src/formats/*"
    # fixtures by key, and back
    assert paths.fixture("tiff/bilevel.tif") == tiff.fixtures / "bilevel.tif"
    assert paths.fixture("zarr2") == paths.of("zarr2").fixtures
    assert paths.fixture_key(paths.fixture("dicom_series/a/b")) == "dicom_series/a/b"
    assert "dicom_series" in paths.fixture_dirs()
    # a group of a format's inputs, in its format's home: by its group template, or by the kind's
    assert paths.rel(paths.of("dicom_series").fixtures) == "formats/dicom/series"
    assert paths.each("fixtures")["dicom_series"] == paths.fixture("dicom_series")
    assert paths.owner("formats/dicom/series/slices/a.dcm") == ("fixtures", "dicom_series")
    assert paths.owner("formats/dicom/fixtures/x.dcm") == ("fixtures", "dicom")
    assert "generators" not in paths.fixture_dirs()
    # a path's owner: the most specific kind, and only a known format or fixture directory
    assert paths.owner("formats/ome-zarr/stored-arrays.md") == ("stored_arrays", "ome-zarr")
    assert paths.owner("formats/tiff/changes/x.md") == ("changes", "tiff")
    assert paths.owner("rust/refkv-core/src/formats/ome_zarr/mod.rs") == ("core", "ome-zarr")
    assert paths.owner("python/src/refkv/formats/ome_zarr/codecs.py") == ("python", "ome-zarr")
    assert paths.owner("formats/dicom/conformance/series.jsonl") == ("manifest", "dicom_series")
    assert paths.owner("spec/changes/zarrify/x.md") is None
    assert paths.owner("spec/zarrify.md") is None
    assert paths.owner("formats/tiff/spec.md", kinds=("docs",)) is None
    # each existing file of a kind, by name, through `{p}` or `{m}`
    assert paths.each("corpus")["ome-zarr"] == ome.corpus
    assert paths.each("core")["ome-zarr"] == ome.core
    assert paths.each("manifest")["dicom_series"] == paths.ROOT / "formats/dicom/conformance/series.jsonl"
    # whether a path is of a kind, by its template or a group's, of a format or not
    assert paths.matches("manifest", "formats/tiff/conformance/manifest.jsonl")
    assert paths.matches("manifest", "formats/gone/conformance/manifest.jsonl")
    assert paths.matches("manifest", "formats/dicom/conformance/series.jsonl")
    assert not paths.matches("manifest", "formats/tiff/conformance/series.jsonl")
    assert not paths.matches("manifest", "formats/tiff/conformance/manifest.jsonl.orig")
    assert not paths.matches("manifest", "formats/a/b/conformance/manifest.jsonl")
    assert set(paths.each("profile")) == set(paths.names())
    # paths.json is the templates and shared locations, and the formats' names, as `just profiles` writes it
    assert paths.PATHS_JSON.read_text(encoding="utf-8") == paths.as_json()


def test_rendered():
    # the files of the kinds the site renders, as Sphinx matches its patterns (`**` crossing directories)
    patterns = Matcher([paths.template(kind, "*") + below for kind, below in paths.RENDERED.items()])
    # the working tree's files, tracked or not, but not deleted; an ignored file, which the glob
    # sees too, is left out of both sides
    listed = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
                            cwd=paths.ROOT, check=True, capture_output=True, text=True).stdout.split("\0")[:-1]
    files = {f for f in listed if (paths.ROOT / f).is_file()}
    rendered = {paths.rel(f) for f in paths.rendered()}
    assert sorted(rendered & files) == sorted(f for f in files if patterns(f))
    assert paths.of("tiff").spec in paths.rendered()


def test_fixture_tree(tmp_path: Path):
    # the repository's: every fixture file by its key, as one walk of the fixtures gives them
    tree = paths.fixture_tree()
    keys = [key for key, _ in tree.files()]
    assert keys == sorted(paths.fixture_key(p) for d in paths.fixture_dirs()
                          for p in paths.of(d).fixtures.rglob("*") if p.is_file() and not p.is_symlink())
    assert tree.path("tiff/bilevel.tif") == paths.fixture("tiff/bilevel.tif")
    assert tree.key(paths.fixture("zarr2/zarr2_hierarchy")) == "zarr2/zarr2_hierarchy"
    # a tree laid out as <root>/<directory>/, and what it refuses
    (tmp_path / "a" / "s").mkdir(parents=True)
    (tmp_path / "a" / "s" / "x").write_bytes(b"1")
    (tmp_path / "a" / "y").write_bytes(b"22")
    (tmp_path / "b").mkdir()
    (tmp_path / "loose").write_bytes(b"")
    (tmp_path / "a" / "link").symlink_to(tmp_path / "loose")
    under = paths.FixtureTree.under(tmp_path)
    assert list(under.dirs) == ["a", "b", "loose"]  # a file at the top is keyed by its name
    assert [(k, d) for k, _, d in under.walk()] == [("a", True), ("a/s", True), ("a/s/x", False),
                                                    ("a/y", False), ("b", True), ("loose", False)]
    assert [k for k, _ in under.files("a/s")] == ["a/s/x"]
    assert [k for k, _ in under.files("a//s/")] == ["a/s/x"]
    assert under.path("a/s/x") == tmp_path / "a" / "s" / "x"
    assert under.path("a//s/x") == tmp_path / "a" / "s" / "x"  # as a path reads it
    assert under.path("a/../loose") is None
    assert under.path("loose") == tmp_path / "loose"
    assert under.path("c") is None
    assert under.walk("c") == []


def test_fixture_tree_key_outside_its_directories(tmp_path: Path):
    with pytest.raises(ValueError, match="not in a fixture directory"):
        paths.FixtureTree.under(tmp_path).key(tmp_path / "x")


def test_fixture_key_outside_the_fixtures():
    with pytest.raises(ValueError, match="not under a fixture directory"):
        paths.fixture_key(paths.ROOT / "spec" / "zarrify.md")


def test_unknown_kind():
    with pytest.raises(KeyError):
        paths.template("nothing", "tiff")


def test_main(capsys: pytest.CaptureFixture[str]):
    assert paths.main(["paths.py", "corpus", "ome-zarr"]) == 0
    assert paths.main(["paths.py", "phkv_fixtures"]) == 0
    assert capsys.readouterr().out == "formats/ome-zarr/conformance/corpus.txt\nconformance/phkv/fixtures\n"
    assert paths.main(["paths.py", "each"]) == 0
    each = json.loads(capsys.readouterr().out)
    assert each == {kind: [[name, paths.rel(path)] for name, path in paths.each(kind).items()]
                    for kind in paths.TEMPLATES}
    assert all(paths.template("corpus", name) == rel for name, rel in each["corpus"])
    assert paths.main(["paths.py", "each", "fixtures"]) == 0
    assert capsys.readouterr().out.split() == [paths.rel(d) for d in paths.each("fixtures").values()]


def test_main_usage(capsys: pytest.CaptureFixture[str]):
    assert paths.main(["paths.py", "nothing"]) == 2
    assert "usage:" in capsys.readouterr().err
