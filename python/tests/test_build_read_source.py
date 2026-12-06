"""refkv.build.read_source: the source an archive was made from, read again (spec/conventions.md §8
<https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>), and one test per
way it refuses."""

import shutil
from pathlib import Path

import paths
import pytest

from refkv import ReferenceStore
from refkv.build import read, read_source
from refkv.errors import ResolutionError
from refkv.zarrify import zarrify


@pytest.mark.parametrize("given", ["tiff/strips_tcyx_uint16_lzw.ome.tif", "zarr2/zarr2_objects/",
                                   "nrrd/nrrd_detached_raw.nhdr"])
def test_an_archives_source_is_read_again_as_read_reads_it(tmp_path, monkeypatch, given):
    """A file's (where `refkv_source/file` references it), a store's and a file read as a store's (at
    the root's `source.url`), each resolved against the archive's place: the IR is the one `read`
    gives of the source, of the same sources (named by the place they were read at, since the
    archive's names are relative)."""
    source = paths.fixture(given.rstrip("/"))
    if not source.exists():
        raise AssertionError(f"no fixture {given}")
    copy = tmp_path / source.name
    if source.is_dir():
        shutil.copytree(source, copy)
    else:
        for f in source.parent.iterdir():  # a detached header's data file beside it
            if f.is_file():
                shutil.copy(f, tmp_path / f.name)
    monkeypatch.chdir(tmp_path)
    name = copy.name + ("/" if source.is_dir() else "")
    zarrify(name).save_vzip("out.vzip")
    with read_source("out.vzip") as again, read(name) as want:
        assert (again.profile, len(again.ir), again.description) == (want.profile, len(want.ir), want.description)
        assert [(Path(s.url or "").name, s.size) for s in again.sources] == \
            [(Path(s.url or "").name, s.size) for s in want.sources]


def test_a_file_that_changed_since_the_archive_is_refused(tmp_path, monkeypatch):
    shutil.copy(paths.of("tiff").fixtures / "strips_tcyx_uint16_lzw.ome.tif", tmp_path / "a.tif")
    monkeypatch.chdir(tmp_path)
    zarrify("a.tif").save_vzip("out.vzip")
    with open("a.tif", "ab") as f:
        f.write(b"x")
    with pytest.raises(ResolutionError, match="the file changed since the archive was made"):
        read_source("out.vzip")


def test_an_archive_refkv_did_not_write_is_refused(tmp_path):
    ReferenceStore({"zarr.json": b'{"zarr_format": 3, "node_type": "group", "attributes": {}}'}).save_vzip(
        tmp_path / "out.vzip")
    with pytest.raises(ValueError, match="its root declares no refkv convention"):
        read_source(tmp_path / "out.vzip")


def test_an_archives_root_is_read_whatever_the_limits_of_a_profiles_documents(tmp_path, monkeypatch):
    """The root is refkv's own text: the JSON limits of the documents a profile reads do not bound it
    (spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>)."""
    shutil.copy(paths.of("tiff").fixtures / "strips_tcyx_uint16_lzw.ome.tif", tmp_path / "a.tif")
    monkeypatch.chdir(tmp_path)
    zarrify("a.tif").save_vzip("out.vzip")
    with read_source("out.vzip", limits={"json_bytes": 1, "json_depth": 1}) as again, read("a.tif") as want:
        assert (again.profile, len(again.ir)) == (want.profile, len(want.ir))
