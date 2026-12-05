"""The NRRD IR: the Rust parser and its schema, the image projection (formats/nrrd/spec.md) against
pynrrd's reading of every accepted input, the references to every file, the edge chunks
copied past a payload, and the host's side: a detached header's data file probed beside it, from
a local directory and over HTTP, where a missing file is a 404. NRRD has no frozen Python
reference; rust/refkv-core/tests/nrrd.rs checks the layout's details and each rejection's message."""

from __future__ import annotations

import re
from pathlib import Path, PurePosixPath

import nrrd
import numpy as np
import paths
import pytest
import zarr
from ir_helpers import unreferenced
from outputs import zarrified as zarrify
from proxy import Proxy

import refkv.zarr
from refkv import _core
from refkv._narrow import at, mapping, ndarray, sequence, string
from refkv.host import object_url
from refkv.ir.output import Output
from refkv.policy import Policy
from refkv.zarrify import Rejected

NRRD = paths.of("nrrd").fixtures
INPUTS = sorted(p for p in NRRD.iterdir() if p.suffix in (".nrrd", ".nhdr") and "reject" not in p.name)
URL = "https://data.test/nrrd/{}"
pytestmark = pytest.mark.filterwarnings("ignore:Duplicate header field")


@pytest.fixture(autouse=True)
def duplicate_keys(monkeypatch):
    """pynrrd reads nrrd_header_everything's repeated key, which NRRD allows (its last value
    counts), within each test alone."""
    monkeypatch.setattr(nrrd.reader, "ALLOW_DUPLICATE_FIELD", True)


def zarrified(path: Path, url: str | None = None, policy: Policy | None = None,
              chunking: _core.Chunking | None = None) -> tuple[Output, zarr.Group]:
    fmt, out = zarrify(str(path), url=url, policy=policy, chunking=chunking)
    assert fmt == "nrrd"
    assert out.store
    return out, zarr.open_group(refkv.zarr.store(out.to_store(policy=policy)), mode="r", zarr_format=3)


def pynrrd_read(path: Path, tmp: Path):
    """pynrrd's reading. With the gzip or bzip2 encoding and a byte skip it skips the bytes of the
    decompressed data, as the NRRD definition says, but first seeks as far into the compressed stream:
    it reads a copy with as many bytes before the stream."""
    if path.name not in ("nrrd_gzip_byte_skip.nrrd", "nrrd_bz2_byte_skip.nrrd"):
        return nrrd.read(str(path), index_order="C")  # the header's last axis first
    end = path.read_bytes().index(b"\n\n") + 2
    copy = tmp / path.name
    copy.write_bytes(path.read_bytes()[:end] + bytes(4) + path.read_bytes()[end:])
    return nrrd.read(str(copy), index_order="C")


def expected(path: Path, root: zarr.Group, tmp: Path) -> np.ndarray:
    """pynrrd's array, its axes put in the image's order by the root's `axes` (each header axis's
    image axis, fastest first)."""
    data, _ = pynrrd_read(path, tmp)
    stored = [string(a) for a in reversed(sequence(at(root.attrs, "refkv_zarrified", "nrrd", "axes")))]
    names = [string(mapping(a)["name"]) for a in sequence(at(root.attrs, "ome", "multiscales", 0, "axes"))]
    return np.transpose(data, [stored.index(n) for n in names])


@pytest.mark.parametrize("path", INPUTS, ids=lambda p: p.name)
def test_inputs_match_pynrrd_and_reference_every_file(path, tmp_path):
    """Every accepted input's array, read back through zarr-python, is pynrrd's (values, data
    type, axes in the image's order); every file of the input is referenced whole, each a source of
    the archive: a detached header's file, which no chunk references, under `refkv_source/objects/`."""
    out, root = zarrified(path)
    got = ndarray(root.get_array("0")[...])
    want = expected(path, root, tmp_path)
    assert got.dtype == want.dtype.newbyteorder("=")
    assert got.shape == want.shape
    assert np.array_equal(got, want, equal_nan=got.dtype.kind == "f")
    # the input's files, as pynrrd reads the header: the header, and a detached header's data file
    data_file = nrrd.read_header(str(path)).get("data file")
    files = [path.name, *([str(PurePosixPath(data_file))] if data_file is not None else [])]
    assert out.sizes == {k: (path.parent / k).stat().st_size for k in files}
    assert unreferenced(out) == []
    sources = out.table()[0]
    assert all(object_url(out.url, k) in sources for k in out.sizes)
    if "data_file" in mapping(at(root.attrs, "refkv_zarrified", "nrrd")):  # the header file, which no chunk references
        assert out.refs[f"refkv_source/objects/{path.name}"] == [("object", path.name, 0, out.sizes[path.name])]
    # an entry under refkv_source/objects/ is an object of the input, whole: referenced or copied
    for key, parts in out.refs.items():
        if key.startswith("refkv_source/objects/"):
            k = key.removeprefix("refkv_source/objects/")
            assert parts == [("object", k, 0, out.sizes[k])], key
    for key, value in out.bytes_entries.items():
        if key.startswith("refkv_source/objects/"):
            assert value == (path.parent / key.removeprefix("refkv_source/objects/")).read_bytes(), key
    out.to_store().save_vzip(str(tmp_path / "a.vzip"))


def test_edge_chunks_past_the_payload_are_copied(tmp_path):
    """An edge chunk whose reference (its range and its zero padding) does not fit in a payload
    is copied into the archive, padding included (formats/nrrd/spec.md §8.5
    <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#85-chunks>): with a payload
    limit of 8 bytes, the padded edge chunk of nrrd_chunk_edge.nrrd is copied, by the run's last
    batch, and the array is still pynrrd's."""
    path = NRRD / "nrrd_chunk_edge.nrrd"
    out, root = zarrified(path, chunking=_core.Chunking(copy_threshold=8))
    assert "0/c/2/0/0" in out.bytes_entries
    assert "0/c/2/0/0" not in out.refs
    assert np.array_equal(ndarray(root.get_array("0")[...]), expected(path, root, tmp_path))


def test_a_url_that_does_not_name_the_header_file_is_rejected():
    with pytest.raises(Rejected, match=re.escape("does not name the header file")):
        zarrify(str(NRRD / "nrrd_detached_raw.nhdr"), url=URL.format("other.nhdr"))


def test_a_url_with_a_query_is_rejected():
    with pytest.raises(Rejected, match=r"NRRD input .* has a query or a fragment"):
        zarrify(str(NRRD / "nrrd_detached_raw.nhdr"), url=URL.format("nrrd_detached_raw.nhdr?x"))


@pytest.fixture(scope="module")
def server(tmp_path_factory):
    """The fixtures served over HTTP by the harness proxy (ranges, and a 404 for a file that is
    not there): the directory's URL, ending in `/`."""
    return Proxy(NRRD, tmp_path_factory.mktemp("cache")).base + "f/"


def test_over_http_the_data_file_is_probed_beside_the_header(server, tmp_path):
    """The host opens the data file at the header's directory (a directory below it here): the
    archive's sources are the two files, and the root names the header."""
    policy = Policy(allow_private_hosts=True)
    path = NRRD / "nrrd_detached_gzip.nhdr"
    fmt, out = zarrify(server + path.name, policy=policy)
    assert fmt == "nrrd"
    assert out.store
    assert set(out.sizes) == {"nrrd_detached_gzip.nhdr", "nrrd_detached_gzip_files/data.raw.gz"}
    assert out.url == server
    assert out.summary["listingRequests"] == 1
    out.to_store(policy=policy).save_vzip(str(tmp_path / "a.vzip"), policy=policy)
    g = zarr.open_group(refkv.zarr.open(str(tmp_path / "a.vzip"), policy=policy), mode="r", zarr_format=3)
    assert at(g.attrs, "refkv_zarrified", "source") == {"url": server + path.name}
    assert np.array_equal(ndarray(g.get_array("0")[...]), expected(path, g, tmp_path))


def test_over_http_a_missing_data_file_is_rejected(server):
    with pytest.raises(Rejected, match=re.escape('the data file "image.raw" does not exist')):
        zarrify(server + "nrrd_reject_detached_missing.nhdr", policy=Policy(allow_private_hosts=True))


def test_gzip_with_a_byte_skip_passes_over_decompressed_bytes():
    """The gzip stream's first bytes are the byte skip's (formats/nrrd/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>): a `refkv.skip` codec
    passes over them, in the one chunk."""
    _, root = zarrified(NRRD / "nrrd_gzip_byte_skip.nrrd")
    array = root.get_array("0")
    metadata = mapping(array.metadata.to_dict())
    codecs = [mapping(c) for c in sequence(metadata["codecs"])]
    assert [c["name"] for c in codecs][-3:] == ["bytes", "refkv.skip", "gzip"]
    assert codecs[-2]["configuration"] == {"length": 4}
    assert array.chunks == array.shape == (5, 6)
