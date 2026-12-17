"""Zarr v3 stores, listed and zipped, through the Rust IR (rust/refkv-core/src/formats/zarr3/mod.rs;
formats/zarr3/spec.md), against zarr-python, the independent reader: every array the archive
presents reads, through refkv.zarr and zarr-python, as zarr-python reads it from the store
itself, with the same metadata and attributes but the convention's declaration. The store is
read from a copy without its empty objects, which the profile reads as absent chunks and
zarr-python fails on; a zip file is extracted, the last entry of a name winning, as Python's
zipfile reads it.

The hierarchies' structure, the attributes moved, the nodes left out and `refkv_source` are tested
in rust/refkv-core/tests/zarr3.rs; the rejected fixtures in test_rejects.py; the browser code's
output against this one by tools/compare.py.
"""

import json
import shutil
import zipfile
from pathlib import Path

import numpy as np
import paths
import pytest
import zarr
from ir_helpers import json_entry, nested_json
from outputs import zarrified as zarrify
from proxy import Proxy
from zarr.storage import LocalStore

import refkv.zarr
import refkv.zarrify
from refkv._narrow import mapping, ndarray
from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.policy import Policy

FIXTURES = paths.of("zarr3").fixtures
DECLARATION = ("zarr_conventions", "refkv_zarrified")
# a codec no reader has, which the profile passes through: zarr-python cannot read either side
UNKNOWN_CODEC = "custom"

INPUTS = ["zarr3_hierarchy", "zarr3_codecs", "zarr3_scalar_root", "zarr3_rectilinear", "zarr3_left_out",
          "zarr3_hierarchy.zip", "zarr3_deflated_documents.zip", "zarr3_compressed_chunks.zip"]


def source(name: str, tmp: Path) -> LocalStore:
    path, copy = FIXTURES / name, tmp / "source"
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as z:
            z.extractall(copy)
    else:
        shutil.copytree(path, copy)
    for f in copy.rglob("*"):
        if f.is_file() and f.stat().st_size == 0:
            f.unlink()
    return LocalStore(copy, read_only=True)


@pytest.mark.parametrize("name", INPUTS)
def test_the_arrays_read_as_zarr_python_reads_the_store(name, tmp_path):
    base = Proxy(FIXTURES, tmp_path).base
    policy = Policy(allow_private_hosts=True)
    url = f"{base}f/{name}" + ("" if name.endswith(".zip") else "/")
    fmt, out = zarrify(url, policy=policy)
    assert fmt == "zarr3"
    got, want = refkv.zarr.store(out.to_store(policy=policy)), source(name, tmp_path)
    out.to_store(policy=policy).save_vzip(str(tmp_path / "a.vzip"), policy=policy)
    with zipfile.ZipFile(tmp_path / "a.vzip") as z:
        paths = [n.removesuffix("zarr.json").rstrip("/") for n in z.namelist() if n.endswith("zarr.json")
                 and not n.startswith("refkv_source/") and json.loads(z.read(n))["node_type"] == "array"]
    paths = [p for p in paths if p != UNKNOWN_CODEC]
    assert paths
    for path in paths:
        a = zarr.open_array(got, path=path, mode="r", zarr_format=3)
        b = zarr.open_array(want, path=path, mode="r", zarr_format=3)
        # every member as the store has it, but the attributes, which gain the declaration
        got_doc, want_doc = a.metadata.to_dict(), b.metadata.to_dict()
        assert {k: v for k, v in mapping(got_doc.pop("attributes")).items() if k not in DECLARATION} == \
               want_doc.pop("attributes"), path
        assert got_doc == want_doc, path
        x, y = ndarray(a[...]), ndarray(b[...])
        if x.dtype.kind in "TO":
            x, y = x.astype(object), y.astype(object)
        assert np.array_equal(x, y, equal_nan=x.dtype.kind in "fc"), path


def test_a_local_directory_is_named_by_its_own_file_url():
    """A store's object URLs are the store's (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): a directory given
    no URL it is served from is named by its own `file:` URL; a zip file, a file input, by its
    path."""
    fmt, out = zarrify(str(FIXTURES / "zarr3_hierarchy"))
    assert fmt == "zarr3"
    assert out.url == (FIXTURES / "zarr3_hierarchy").as_uri() + "/"
    fmt, out = zarrify(str(FIXTURES / "zarr3_hierarchy.zip"))
    assert fmt == "zarr3"
    assert out.url.endswith("zarr3_hierarchy.zip")


def test_an_array_of_more_than_32_axes_is_a_stored_array(tmp_path):
    """formats/zarr3/stored-arrays.md: an array of 40 axes is a stored array, as one of 2 is, and its
    one chunk its unit; the profile presents neither more nor less for it."""

    def array(name: str, n: int) -> None:
        (tmp_path / name).mkdir()
        (tmp_path / name / "zarr.json").write_text(json.dumps({
            "zarr_format": 3, "node_type": "array", "shape": [1] * n, "data_type": "uint8",
            "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [1] * n}},
            "chunk_key_encoding": {"name": "default"}, "fill_value": 0, "codecs": [{"name": "bytes"}]}))
        chunk = tmp_path / name / "c" / Path(*["0"] * n)
        chunk.parent.mkdir(parents=True)
        chunk.write_bytes(b"\x07")

    (tmp_path / "zarr.json").write_text(json.dumps({"zarr_format": 3, "node_type": "group"}))
    array("wide", 40)
    with read(tmp_path) as parsed:
        stored = parsed.ir.stored_arrays()
        assert [len(a.grid.axes) for a in stored.arrays if a.grid is not None] == [40]
        assert len(parsed.ir.units(0)) == 1
    _, alone = zarrify(str(tmp_path))
    array("narrow", 2)
    _, both = zarrify(str(tmp_path))
    assert not any(k.startswith("wide/") for k in {**alone.refs, **alone.bytes_entries})
    assert any(k.startswith("narrow/") for k in {**both.refs, **both.bytes_entries})


def test_a_root_array_of_more_than_32_axes_is_held_and_not_presented(tmp_path):
    """The parser holds the root's document whatever its axes, and only the projection, from the
    source model's `max_dims`, refuses an array of more than 32 at the root (formats/zarr3/spec.md
    §7.6 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#76-the-description>)."""
    doc = {"zarr_format": 3, "node_type": "array", "shape": [1] * 33, "data_type": "uint8",
           "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": [1] * 33}},
           "chunk_key_encoding": {"name": "default"}, "fill_value": 0, "codecs": [{"name": "bytes"}]}
    (tmp_path / "zarr.json").write_text(json.dumps(doc))
    with read(tmp_path) as parsed:
        assert mapping(parsed.description)["documents"] == ["zarr.json"]
    with pytest.raises(refkv.zarrify.Rejected, match=r"/: shape \[1, 1, .*\] is not up to 32 sizes"):
        zarrify(str(tmp_path))


def test_a_document_past_the_default_depth_refuses_and_raised_is_presented(tmp_path):
    """A group below the root whose `zarr.json` nests past `json_depth`'s default is `BudgetExceeded`
    naming it, not a node left out, and with the limit raised it is presented with its attributes."""
    attributes = {"deep": nested_json(300)}
    group = {"zarr_format": 3, "node_type": "group", "attributes": {}}
    (tmp_path / "a").mkdir()
    (tmp_path / "zarr.json").write_text(json.dumps(group))
    (tmp_path / "a" / "zarr.json").write_text(json.dumps({**group, "attributes": attributes}))
    with pytest.raises(BudgetExceeded) as e:
        refkv.zarrify.zarrify(str(tmp_path))
    assert e.value.limit == "json_depth"
    out = refkv.zarrify.zarrify(str(tmp_path), limits={"json_depth": 512}).mapping
    assert json_entry(out, "a/zarr.json")["attributes"]["deep"] == attributes["deep"]
