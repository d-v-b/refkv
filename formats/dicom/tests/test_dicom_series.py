"""The DICOM store form (formats/dicom/spec.md §9
<https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#9-the-store-form>): series
grouped, slices sorted and stacked, a slide's levels as multiscales, each file's hierarchy kept, and
one test per thing that keeps a series apart. Every plane is compared with pydicom's reading of its
file."""

import json
import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any
from xml.sax.saxutils import escape

import numpy as np
import paths
import pydicom
import pytest
import zarr
from zarr.core.sync import sync

import refkv.zarr
from refkv._narrow import at, ndarray, sequence
from refkv._sync import run
from refkv.errors import BudgetExceeded
from refkv.formats.dicom.store_form import zarrify_series_async
from refkv.pb import Range
from refkv.policy import Policy, crc32c
from refkv.zarrify import DicomSource, Rejected, zarrify, zarrify_async, zarrify_store

SERIES = paths.of("dicom_series").fixtures
URL = "https://example.org/series/"


def joined(name: str) -> tuple[Any, Any]:
    """(the store's root group, its output's summary), its files read where they are, so that the
    references read too."""
    directory = SERIES / name
    keys = sorted(p.relative_to(directory).as_posix() for p in directory.rglob("*") if p.suffix == ".dcm")
    others = sorted(p.relative_to(directory).as_posix() for p in directory.rglob("*")
                    if p.is_file() and p.suffix != ".dcm")
    read = lambda k: zarrify_async(DicomSource(str(directory / k)))  # noqa: E731
    out = run(zarrify_series_async(keys, others, URL, read, workers=4))
    store = out.to_store(info={"format": "dicom"})
    return zarr.open_group(refkv.zarr.store(store), mode="r", zarr_format=3), out.summary


def own(group: Any) -> Any:
    return at(group.attrs, "refkv_zarrified", "dicom")


@pytest.mark.parametrize(("name", "uid", "order"), [
    ("slices", "1.2.3.4", ["c.dcm", "a.dcm", "e.dcm", "b.dcm", "d.dcm"]),
    ("uneven_rgb", "1.2.3.5", ["c.dcm", "b.dcm", "a.dcm"]),
    ("numbered", "1.2.3.6", ["y.dcm", "x.dcm", "z.dcm"]),
])
def test_stacks_a_series_by_position_or_number(name, uid, order):
    """The array `0` holds each file's image at its place, along `z`, after `c`; each file's own
    hierarchy is under `instances/`, with the reference to its bytes, and each chunk references its
    file."""
    root, _ = joined(name)
    group = root[uid]
    described = own(group)
    assert described["kind"] == "stack"
    assert [at(i, "key") for i in sequence(described["instances"])] == order
    array = group["0"]
    planes = [pydicom.dcmread(SERIES / name / key).pixel_array for key in order]
    want = np.stack(planes)
    rgb = want.ndim == 4
    want = np.moveaxis(want, -1, 0) if rgb else want
    np.testing.assert_array_equal(ndarray(array[...]), want)
    assert array.metadata.dimension_names == (("c", "z", "y", "x") if rgb else ("z", "y", "x"))
    image: Any = at(group.attrs, "ome", "multiscales", 0)
    assert [at(a, "name") for a in sequence(at(image, "axes"))] == list(array.metadata.dimension_names)
    for j, key in enumerate(order):
        instance = group[f"instances/{j}"]
        plane = np.moveaxis(planes[j], -1, 0) if rgb else planes[j]
        np.testing.assert_array_equal(ndarray(instance["0"][...]), plane)
        assert at(instance.attrs, "refkv_zarrified", "profile") == "dicom"
        assert sync(instance.store.exists(f"{instance.path}/refkv_source/file")), key
    scale: Any = at(image, "datasets", 0, "coordinateTransformations", 0, "scale")
    if name == "slices":
        assert described["spacing"] == pytest.approx(2.5)
        assert scale == pytest.approx([2.5, 0.5, 0.25])
        assert at(image, "axes", 0, "unit") == "millimeter"
        assert [at(i, "position") for i in sequence(described["instances"])] == pytest.approx([0, 2.5, 5, 7.5, 10])
    else:
        assert "spacing" not in described  # uneven gaps, or no positions
        assert scale[0 + rgb] == 1
        axis: Any = at(image, "axes", 0 + rgb)
        assert "unit" not in axis


def test_records_what_it_did_not_read():
    """A file the profile rejects and an object that is not a file are recorded."""
    root, summary = joined("slices")
    described = own(root)
    assert described["series"] == [{"series_instance_uid": "1.2.3.4", "path": "1.2.3.4", "kind": "stack",
                                    "instances": 5}]
    assert described["rejected"] == [{"key": "broken.dcm", "reason": "not a DICOM file"}]
    assert described["other_objects"] == ["notes.txt"]
    assert summary["rejected"] == 1
    assert summary["others"] == 1


def test_references_every_object_no_instance_references(tmp_path):
    """Every object no instance's hierarchy references whole (a rejected file, an object that is not
    one) is referenced at `refkv_source/objects/<k>`, an empty one is named in `refkv_source`'s
    `empty`, and an accepted file's bytes are its instance's `refkv_source/file`
    (spec/conventions.md §8 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>)."""
    for f in (SERIES / "slices").iterdir():
        (tmp_path / f.name).write_bytes(f.read_bytes())
    (tmp_path / "empty.bin").write_bytes(b"")
    store = zarrify(f"{tmp_path}/", url=URL)
    kept = {k for k in store.mapping if k.startswith("refkv_source/objects/")}
    assert kept == {"refkv_source/objects/broken.dcm", "refkv_source/objects/notes.txt"}
    for k in kept:
        r = store.mapping[k]
        assert isinstance(r, Range)
        name = k.removeprefix("refkv_source/objects/")
        assert (store.sources[r.source].url, r.offset, r.length) == (URL + name, 0, (tmp_path / name).stat().st_size)
    document = store.mapping["refkv_source/zarr.json"]
    assert isinstance(document, bytes)
    assert json.loads(document)["attributes"]["refkv_zarrified"]["dicom"] == {"empty": ["empty.bin"]}
    assert sum(k.endswith("/refkv_source/file") for k in store.mapping) == 5
    # with checksums, each of those references carries its object's CRC-32C
    checked = zarrify(f"{tmp_path}/", url=URL, checksums=True)
    for k in kept:
        r = checked.mapping[k]
        assert isinstance(r, Range)
        assert r.crc32c == crc32c((tmp_path / k.removeprefix("refkv_source/objects/")).read_bytes())


def test_refuses_a_store_past_the_limit_of_objects_every_store_has():
    """The store form holds to the limit `objects` every store has, which the caller raises
    (spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>)."""
    with pytest.raises(BudgetExceeded, match="budget: more than 3 objects") as e:
        zarrify(str(SERIES / "slices"), URL, limits={"objects": 3})
    assert e.value.limit == "objects"
    assert zarrify(str(SERIES / "slices"), URL, limits={"objects": 2**62}).mapping


@pytest.mark.parametrize(("limit", "most", "what"),
                         [("requests", 4, "object reads"), ("bytes_read", 3499, "bytes read")])
def test_refuses_a_store_whose_files_read_past_a_limit_in_all(limit, most, what):
    """The store form holds its files' reads to the store's limits `requests` and `bytes_read` in
    all, as the core's store runs hold a store's (spec/zarrify.md §1.10
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): each of `slices`' five
    files reads its 700 bytes in one request, within the limit, and the five together pass it."""
    default = dict(zarrify(str(SERIES / "slices"), URL).mapping)
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(SERIES / "slices"), URL, limits={limit: most})
    assert (e.value.limit, str(e.value)) == (limit, f'budget: more than {most} {what} (limit "{limit}")')
    for raised in (most + 1, 2**62):
        assert dict(zarrify(str(SERIES / "slices"), URL, limits={limit: raised}).mapping) == default


@pytest.fixture
def slices_bucket() -> Iterator[str]:
    """`slices` served on 127.0.0.1 as the objects under `s/` of an S3-like bucket `b`: its URL."""
    objects = {f.name: f.read_bytes() for f in (SERIES / "slices").iterdir()}

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):  # noqa: A002 (the base class's signature)
            pass

        def do_GET(self):
            path = self.path.split("?", 1)[0]
            if path == "/b/":
                contents = "".join(f"<Contents><Key>s/{escape(k)}</Key><Size>{len(v)}</Size></Contents>"
                                   for k, v in sorted(objects.items()))
                body, status = (f'<?xml version="1.0"?><ListBucketResult><IsTruncated>false</IsTruncated>{contents}'
                                "</ListBucketResult>").encode(), 200
            else:
                data = objects[path.removeprefix("/b/s/")]
                a, b = (int(x) for x in self.headers["Range"].removeprefix("bytes=").split("-"))
                body, status = data[a:b + 1], 206
                self.send_response(status)
                self.send_header("Content-Range", f"bytes {a}-{a + len(body) - 1}/{len(data)}")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
                return
            self.send_response(status)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    yield f"http://127.0.0.1:{server.server_address[1]}/b/s/"
    server.shutdown()
    server.server_close()


@pytest.mark.parametrize(("limit", "most", "what"),
                         [("requests", 5, "object reads"), ("bytes_read", 3515, "bytes read")])
def test_counts_the_reads_that_open_a_remote_store_s_files(slices_bucket, limit, most, what):
    """A remote store's files are each read whole by the request that opens them, which the store's
    reads count, a rejected file's too: `slices`' six files, `broken.dcm`'s 16 bytes among them, in
    six requests of 3516 bytes."""
    policy = Policy(allow_private_hosts=True)  # the server is on 127.0.0.1
    default = dict(zarrify(slices_bucket, policy=policy).mapping)
    with pytest.raises(BudgetExceeded) as e:
        zarrify(slices_bucket, policy=policy, limits={limit: most})
    assert (e.value.limit, str(e.value)) == (limit, f'budget: more than {most} {what} (limit "{limit}")')
    assert dict(zarrify(slices_bucket, policy=policy, limits={limit: most + 1}).mapping) == default


@pytest.mark.parametrize("uid", ["refkv_source", "refkv_source/objects/x", "a/refkv_source"])
def test_rejects_a_series_at_the_node_of_the_stores_objects(tmp_path, uid):
    """A series whose path, its UID, has a segment `refkv_source` would be a node at or under the
    one the store's objects go under (spec/conventions.md §8
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>)."""
    for f in (SERIES / "slices").glob("[a-e].dcm"):
        ds = pydicom.dcmread(f)
        ds.SeriesInstanceUID = uid
        ds.save_as(tmp_path / f.name)
    with pytest.raises(Rejected, match="would put a node at a refkv_source path"):
        zarrify(f"{tmp_path}/", url=URL)


def test_groups_files_by_series_and_keeps_a_single_file_as_it_is():
    root, _ = joined("two_series")
    assert [at(s, "kind") for s in sequence(own(root)["series"])] == ["stack", "single"]
    single = root["1.2.3.8"]
    assert own(single)["kind"] == "single"
    np.testing.assert_array_equal(ndarray(single["0"][...]), pydicom.dcmread(SERIES / "two_series/b/1.dcm").pixel_array)


def test_makes_a_slides_levels_multiscales():
    """Largest first, with each level's own scale; the label stays out of them."""
    root, _ = joined("slide")
    group = root["1.2.3.13"]
    described = own(group)
    assert described["kind"] == "pyramid"
    assert [at(i, "key") for i in sequence(described["instances"])] == ["c.dcm", "a.dcm", "b.dcm", "label.dcm"]
    image = at(group.attrs, "ome", "multiscales", 0)
    datasets = sequence(at(image, "datasets"))
    assert [at(d, "path") for d in datasets] == ["0", "1", "2"]
    assert [at(d, "coordinateTransformations", 0, "scale") for d in datasets] == [[0.25, 0.25], [0.5, 0.5], [1, 1]]
    assert "3" not in group
    for k, shape in enumerate([(16, 16), (8, 8), (4, 4)]):
        level = group[str(k)]
        assert level.shape == shape
        np.testing.assert_array_equal(ndarray(level[...]), ndarray(group[f"instances/{k}/0"][...]))


@pytest.mark.parametrize(("name", "uid", "reason"), [
    ("repeated_position", "1.2.3.9", "its files repeat a position"),
    ("different_shapes", "1.2.3.10", "b.dcm differs from a.dcm in shape"),
    ("multi_frame", "1.2.3.11", "a series of multi-frame files"),
    ("no_order", "1.2.3.12", "its files have neither one orientation and a position, nor an instance number"),
    ("slide_paths", "1.2.3.14", "its VOLUME files repeat a size, as optical paths or focal planes do"),
])
def test_keeps_a_series_apart_when_it_cannot_be_joined(name, uid, reason):
    """Each case is its own reason; the files stay, and no array is at the group's root."""
    root, _ = joined(name)
    group = root[uid]
    described = own(group)
    assert described["kind"] == "instances"
    assert described["reason"] == reason
    assert "0" not in group
    assert "ome" not in group.attrs
    assert len(sequence(described["instances"])) == 2
    assert isinstance(group["instances/1/0"], zarr.Array)


def test_rejects_a_store_with_no_file_it_reads():
    with pytest.raises(Rejected, match=r"no file of the store is a DICOM file the profile reads: a.dcm: not a DICOM"):
        joined("only_broken")


def test_an_instance_past_a_limit_refuses_the_store():
    """An instance that passes a limit of refkv's budget is the store's error, naming it: not an
    instance the store form records as rejected and leaves out."""
    with pytest.raises(BudgetExceeded) as e:
        zarrify_store(str(SERIES / "slices"), URL, limits={"rows": 1})
    assert e.value.limit == "rows"


def test_chooses_the_form_for_a_store_of_dcm_files():
    """`zarrify` and `zarrify_store` of a directory, its URL naming the sources."""
    for call in (zarrify, zarrify_store):
        store = call(str(SERIES / "slices"), URL)
        assert store.info["format"] == "dicom"
        document = store.mapping["1.2.3.4/0/zarr.json"]
        assert isinstance(document, bytes)
        root = json.loads(document)
        assert root["shape"] == [5, 4, 6]
        reference = store.mapping["1.2.3.4/0/c/0/0/0"]
        assert not isinstance(reference, bytes)
        # the files, and the objects no instance references (a rejected file, an object that is not one)
        assert sorted(s.url for s in store.sources if s.url) == \
            sorted([f"{URL}{k}.dcm" for k in "abcde"] + [f"{URL}broken.dcm", f"{URL}notes.txt"])
