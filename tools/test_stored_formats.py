"""Every profile's stored-arrays file against the registry (stored_formats.py)."""

import paths
import stored_formats


def test_every_profile_has_a_file(tmp_path):
    for name in ("czi", "npy"):
        (tmp_path / paths.template("stored_arrays", name)).parent.mkdir(parents=True)
        (tmp_path / paths.template("stored_arrays", name)).write_text("# x\n")
    # a format's directory with no stored-arrays file
    (tmp_path / paths.template("stored_arrays", "flac")).parent.mkdir(parents=True)
    assert stored_formats.specified(tmp_path) == ["czi", "npy"]
    assert stored_formats.problems(["czi", "npy"], ["czi", "npy"]) == []
    assert stored_formats.check() == []


def test_a_profile_without_a_file():
    assert stored_formats.problems(["czi", "npy", "hdf4"], ["czi", "npy"]) == [
        f"hdf4: no {paths.template('stored_arrays', 'hdf4')}"]


def test_a_file_of_no_profile():
    assert stored_formats.problems(["czi"], ["czi", "npy"]) == [
        f"npy: {paths.template('stored_arrays', 'npy')}, but no profile of the registry but a layout"]
