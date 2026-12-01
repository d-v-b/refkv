"""Every profile's stored-arrays file against the registry (stored_formats.py)."""

import sys
from pathlib import Path

import stored_formats

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import paths


def test_every_profile_has_a_file(tmp_path):
    for name in ("czi", "npy"):
        (tmp_path / paths.template("stored_arrays", name)).parent.mkdir(parents=True)
        (tmp_path / paths.template("stored_arrays", name)).write_text("# x\n")
    (tmp_path / paths.template("spec_dir", "flac")).mkdir()  # a format's directory with no stored-arrays file
    assert stored_formats.specified(tmp_path) == ["czi", "npy"]
    assert stored_formats.problems(["czi", "npy"], ["czi", "npy"]) == []
    assert stored_formats.check() == []


def test_a_profile_without_a_file():
    assert stored_formats.problems(["czi", "npy", "hdf4"], ["czi", "npy"]) == [
        f"hdf4: no {paths.template('stored_arrays', 'hdf4')}"]


def test_a_file_of_no_profile():
    assert stored_formats.problems(["czi"], ["czi", "npy"]) == [
        f"npy: {paths.template('stored_arrays', 'npy')}, but no profile of the registry but a layout"]
