"""The host of a store run (refkv.host.runs, its output a `refkv.ir.output.Output`; design/IR.md §4
<https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): the listing and object
reads of the store readers, under the reader policy, driving the Rust core's Zarr v2 store format
(`zarr2`). One test of the runs over the Zarr v2 and OME-Zarr fixture stores (each node
document read once and concurrently, chunk objects never read, every object of the listing
referenced whole or listed as empty; a store the format rejects reads documents only), and one per
failure."""

import io
import json
import threading
import time
import urllib.error
import zipfile
from email.message import Message
from pathlib import Path
from typing import override
from xml.sax.saxutils import escape

import paths
import pytest
from ir_helpers import unreferenced
from outputs import store_run

from refkv import _core
from refkv.errors import Rejected
from refkv.host import object_url
from refkv.ir.output import Output, from_rust
from refkv.pb import decode_source_table

STORES = sorted(p for f in ("zarr2", "ome-zarr") for p in paths.of(f).fixtures.iterdir() if p.is_dir())
URL = "http://h/b/s/"
LISTING = "http://h/b/?list-type=2&prefix=s%2F"
DOCUMENTS = (".zarray", ".zgroup", ".zattrs")


class FakeS3:
    """An urlopen serving `objects` (key → bytes, or an HTTP status) at URL, counting each
    key's reads and the most reads in flight."""

    def __init__(self, objects: dict, short: frozenset = frozenset()):
        self.objects, self.short = objects, short
        self.by_url = {object_url(URL, k): k for k in objects}
        self.reads: dict[str, int] = {}
        self.inflight = self.most = 0
        self.lock = threading.Lock()

    def __call__(self, req, timeout=None):  # noqa: ARG002 (urlopen's signature)
        class R(io.BytesIO):
            status = 200

            @override
            def __enter__(self):
                return self

            @override
            def __exit__(self, exc_type, exc_val, exc_tb):
                pass

        if req.full_url == LISTING:
            contents = "".join(f"<Contents><Key>s/{escape(k)}</Key><Size>{len(v) if isinstance(v, bytes) else 1}</Size>"
                               "</Contents>" for k, v in sorted(self.objects.items()))
            return R(f"<ListBucketResult><IsTruncated>false</IsTruncated>{contents}</ListBucketResult>".encode())
        key = self.by_url[req.full_url]
        with self.lock:
            self.reads[key] = self.reads.get(key, 0) + 1
            self.inflight += 1
            self.most = max(self.most, self.inflight)
        try:
            time.sleep(0.002)
            v = self.objects[key]
            if isinstance(v, int):
                raise urllib.error.HTTPError(req.full_url, v, "refused", Message(), None)
            return R(v[:-1] if key in self.short else v)
        finally:
            with self.lock:
                self.inflight -= 1


def directory(root: Path) -> dict[str, bytes]:
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob("*") if p.is_file()}


def is_doc(key: str, data: bytes) -> bool:
    return key.rpartition("/")[2] in DOCUMENTS and len(data) > 0


@pytest.mark.parametrize("root", STORES, ids=lambda p: p.name)
def test_a_store_run_reads_each_document_once_and_references_every_object(root, tmp_path):
    objects = directory(root)
    s3 = FakeS3(objects)
    # an OME-Zarr store is a Zarr v2 store to the core's format, whose run names OME-Zarr
    refinement = "ome-zarr" if root.name.startswith("ome_zarr") else None
    if root.name.startswith(("zarr2_reject_", "ome_zarr_reject_")):
        # the Zarr v2 and OME-Zarr rejection fixtures (and only they) are rejected: from the
        # listing, or after reading documents only
        with pytest.raises(Rejected):
            store_run(URL, opener=s3, workers=4, refinement=refinement)
        assert all(is_doc(k, objects[k]) and n == 1 for k, n in s3.reads.items()), s3.reads
        return
    out, _ir, stats = store_run(URL, opener=s3, workers=4, refinement=refinement)
    # each document read once, in one batch, at most 4 at a time; no chunk object read
    docs = set(s3.reads)
    assert s3.reads == dict.fromkeys(docs, 1)
    assert all(is_doc(k, objects[k]) for k in docs)
    assert s3.most <= 4
    assert stats["batches"] == 1
    assert stats["objects"] == len(docs)
    # every object of the listing referenced whole, or listed as empty: one url source each
    assert out.sizes == {k: len(v) for k, v in objects.items()}
    assert unreferenced(out) == []
    assert sorted(set(out.sources)) == sorted(object_url(URL, k) for k, v in objects.items() if v)
    assert len(out.sources) == len(set(out.sources))
    out.to_store().save_vzip(str(tmp_path / "s.vzip"))
    # a local directory gives the same output
    local, _, _ = store_run(str(root), URL, refinement=refinement)
    assert (local.bytes_entries, local.refs) == (out.bytes_entries, out.refs)


def test_a_document_the_store_refuses_fails_the_run():
    s3 = FakeS3({".zgroup": 404, "a/0": b"x"})
    with pytest.raises(urllib.error.HTTPError):
        store_run(URL, opener=s3, workers=2)


def test_a_document_shorter_than_listed_fails_the_run():
    s3 = FakeS3({".zgroup": b'{"zarr_format": 2}', "a/.zarray": b"{}"}, short=frozenset({".zgroup"}))
    with pytest.raises(OSError, match="the listing says"):
        store_run(URL, opener=s3, workers=2)


def test_an_unknown_store_format_is_refused():
    with pytest.raises(ValueError, match="no store format"):
        _core.StoreRun("no-such-format", [("attributes.json", 2)], 4)


def test_the_ignored_keys_are_refkv_source_s_member_ignored():
    """The listed keys the store reader ignores and records (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>) are the member
    `ignored` of refkv_source's source metadata, beside `ir`, in the order of their UTF-8 bytes."""
    root = paths.of("zarr2").fixtures / "zarr2_hierarchy"
    s3 = FakeS3({**directory(root), "z//y": b"1", "./x": b"2", "é/../w": b"3"})
    out, _, _ = store_run(URL, opener=s3, workers=2)
    own = json.loads(out.bytes_entries["refkv_source/zarr.json"])["attributes"]["refkv_zarrified"]["zarr2"]
    assert set(own) == {"ignored"}
    assert own["ignored"] == sorted(["z//y", "./x", "é/../w"], key=str.encode)


def test_a_rejection_names_the_store_format():
    s3 = FakeS3({".zgroup": b'{"zarr_format": 2}', "a/.zgroup": b'{"zarr_format": 3}'})
    with pytest.raises(Rejected, match="zarr_format is not 2") as e:
        store_run(URL, opener=s3, workers=2)
    assert e.value.format == "zarr2"


def test_a_store_output_numbers_its_sources_by_first_use():
    """One url source per object a reference uses, in order of first use (references by
    key, ranges in order), each pinning its listed size; then the data sources, by first
    use too; literals stay."""
    out = Output(URL, refs={
        "b/c/0": [b"\x01", ("object", "x.jp2", 10, 4), (2, 0, 3)],
        "a/c/0": [("object", "y.jp2", 0, 8), (2, 0, 3), (1, 0, 2)],
        "z": [("object", "x.jp2", 0, 1)],
    }, data={b"ab": 1, b"cde": 2}, store=True, sizes={"x.jp2": 20, "y.jp2": 9})
    urls, data, refs = out.table()
    assert urls == [object_url(URL, "y.jp2"), object_url(URL, "x.jp2")]
    assert data == [b"cde", b"ab"]
    assert refs == {"a/c/0": [(0, 0, 8), (2, 0, 3), (3, 0, 2)], "b/c/0": [b"\x01", (1, 10, 4), (2, 0, 3)],
                    "z": [(1, 0, 1)]}


def test_a_store_output_pins_its_objects_listed_sizes(tmp_path):
    """Each url source pins its object's listed size, and an object the listing lacks pins none."""
    out = Output(URL, refs={"a": [("object", "x.jp2", 0, 4)], "b": [("object", "y.jp2", 0, 2)]},
                 store=True, sizes={"x.jp2": 20})
    out.to_store().save_vzip(str(tmp_path / "o.vzip"))
    sources = decode_source_table(zipfile.ZipFile(tmp_path / "o.vzip").read("__vz__/sources"))
    assert [(s.url, s.size) for s in sources] == [(object_url(URL, "x.jp2"), 20), (object_url(URL, "y.jp2"), None)]


def test_a_store_output_refuses_a_reference_to_source_0():
    with pytest.raises(AssertionError, match="source 0"):
        # a range of source 0, which a store's output has none of
        Output(URL, refs={"a": [(0, 4)]}, store=True).table()


def test_a_file_output_keeps_the_cores_numbering():
    """A file's output has one url source, source 0, the file: its (offset, length) parts are
    source 0's, and its data sources keep their indexes."""
    out = Output(URL, refs={"b": [(4, 2), (2, 0, 3)], "a": [b"\x01", (1, 0, 2)]}, data={b"ab": 1, b"cde": 2})
    assert out.table() == ([URL], [b"ab", b"cde"], {"a": [b"\x01", (1, 0, 2)], "b": [(0, 4, 2), (2, 0, 3)]})


def test_a_file_output_refuses_a_reference_to_an_object():
    with pytest.raises(AssertionError, match="a store's object in a file's output"):
        Output(URL, refs={"a": [("object", "x.jp2", 0, 4)]}).table()


def test_a_file_output_refuses_data_sources_out_of_order():
    with pytest.raises(AssertionError, match="data sources out of order"):
        Output(URL, refs={"a": [(2, 0, 2)]}, data={b"ab": 2}).table()


def test_a_core_output_refuses_a_data_source_given_twice():
    with pytest.raises(AssertionError, match="a data source given twice"):
        from_rust((URL, [], [], [b"ab", b"ab"], [], "{}"))
