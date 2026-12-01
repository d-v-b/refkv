from pathlib import Path

import new_format
import paths
import pytest


def _tree(root: Path) -> list[str]:
    return sorted(p.relative_to(root).as_posix() + ("/" if p.is_dir() else "") for p in root.rglob("*"))


def test_new_format(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    # the format's two homes and the directories below them that the templates name, and no file
    made = new_format.create("my-fmt", tmp_path)
    assert made == new_format.directories("my-fmt")
    assert {"formats/my-fmt", "formats/my-fmt/conformance", "formats/my-fmt/fixtures", "formats/my-fmt/generators",
            "formats/my-fmt/tests", "rust/refkv-core/src/formats/my_fmt"} <= set(made)
    assert not {paths.template(kind, "my-fmt") for kind in new_format.LATER} & set(made)
    assert paths.template("python", "my-fmt") not in made
    above = {"formats/", "rust/", "rust/refkv-core/", "rust/refkv-core/src/", "rust/refkv-core/src/formats/"}
    assert _tree(tmp_path) == sorted({f"{d}/" for d in made} | above)
    # from the command line, which says where the files go
    assert new_format.main(["new_format.py", "other"], tmp_path) == 0
    out = capsys.readouterr().out
    assert "formats/other/fixtures/" in out
    assert paths.template("profile", "other") in out
    assert (tmp_path / "formats/other/tests").is_dir()


@pytest.mark.parametrize("name", ["Tiff", "a_b", "-a", "a-", "a--b", "", "a.b", "a/b"])
def test_new_format_refuses_a_name_that_is_no_format_s(tmp_path: Path, name: str) -> None:
    with pytest.raises(ValueError, match="not a format's name"):
        new_format.create(name, tmp_path)
    assert _tree(tmp_path) == []


@pytest.mark.parametrize("name", ["3d", "type", "mod", "async", "def", "class", "lambda"])
def test_new_format_refuses_a_name_no_module_can_have(tmp_path: Path, name: str) -> None:
    with pytest.raises(ValueError, match="its module's name"):
        new_format.create(name, tmp_path)
    assert _tree(tmp_path) == []


def test_new_format_refuses_a_name_whose_words_join_as_a_format_s(tmp_path: Path) -> None:
    planted = tmp_path / paths.template("profile", "hdf5")
    planted.parent.mkdir(parents=True)
    planted.touch()
    with pytest.raises(ValueError, match="is the format hdf5's"):
        new_format.create("hdf-5", tmp_path)
    assert _tree(tmp_path) == ["formats/", "formats/hdf5/", "formats/hdf5/profile.json"]


@pytest.mark.parametrize("module", ["rust/refkv-core/src/project/tiled.rs", "rust/refkv-core/tests/common/"])
def test_new_format_refuses_a_name_a_core_module_beside_its_own_has(tmp_path: Path, module: str) -> None:
    # a module of the core where the format's projection or integration test is mounted beside it
    planted = tmp_path / module
    planted.parent.mkdir(parents=True)
    planted.mkdir() if module.endswith("/") else planted.touch()
    before = _tree(tmp_path)
    with pytest.raises(ValueError, match="is a module's in"):
        new_format.create(Path(module).stem, tmp_path)
    assert _tree(tmp_path) == before


@pytest.mark.parametrize("kind", ["profile", "core", "python", "binding", "fixtures"])
def test_new_format_refuses_a_format_that_exists(tmp_path: Path, kind: str) -> None:
    # any of the format's homes or files
    planted = tmp_path / paths.template(kind, "my-fmt")
    planted.parent.mkdir(parents=True)
    planted.touch()
    before = _tree(tmp_path)
    with pytest.raises(ValueError, match="the format exists"):
        new_format.create("my-fmt", tmp_path)
    assert new_format.main(["new_format.py", "my-fmt"], tmp_path) == 1
    assert _tree(tmp_path) == before


def test_new_format_refuses_a_command_line_without_one_name(tmp_path: Path) -> None:
    assert new_format.main(["new_format.py"], tmp_path) == 2
    assert new_format.main(["new_format.py", "a", "b"], tmp_path) == 2
    assert _tree(tmp_path) == []
