"""N5 stores through the IR (refkv.zarrify → refkv.ir.store → rust/refkv-core/src/formats/n5/mod.rs;
spec/zarrify/n5.md <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/n5.md>). One test
of the accepted fixture stores: the hierarchy outside refkv_source is the frozen reference's
(conformance/zarrify/reference/refkv_reference/n5, revision 25), the references are each a
whole object at the reference's keys, and every other object of the store is referenced whole under
refkv_source/objects/ or listed as empty. One test of the recorded ignored keys, and
one of the rejected fixtures (each rejected by both)."""

import io
import json
import subprocess
import sys
import time
from pathlib import Path
from typing import override
from xml.sax.saxutils import escape

import pytest
from ir_helpers import LEGACY_SOURCE, as_current, current_names, unreferenced
from refkv_reference import virtualize as frozen
from refkv_reference._legacy_common import same
from refkv_reference._legacy_store import StoreOutput
from refkv_reference.revision import STORES_REVISION

from refkv.ir.store import StoreIrOutput, zarrify_store
from refkv.zarrify import Rejected
from refkv.zarrify import _zarrify as zarrify  # the profile output, not the store

FIXTURES = Path(__file__).parents[3] / "fixtures" / "n5"
STORES = sorted(p for p in FIXTURES.iterdir() if p.is_dir())
URL = "https://data.test/n5/{}/"


def files(root: Path) -> dict[str, bytes]:
    return {p.relative_to(root).as_posix(): p.read_bytes() for p in root.rglob("*") if p.is_file()}


def outside_source(refs: dict) -> dict:
    """The references outside refkv_source."""
    return {k: v for k, v in refs.items() if not k.startswith("refkv_source/")}


def test_accepted_stores_have_the_reference_hierarchy_and_reference_every_object():
    accepted = 0
    for root in STORES:
        if root.name.startswith("n5_reject_"):
            continue
        url = URL.format(root.name)
        _, ref = frozen(str(root), url)
        assert isinstance(ref, StoreOutput), root.name
        fmt, out = zarrify(str(root), url=url)
        assert fmt == "n5", root.name
        assert isinstance(out, StoreIrOutput), root.name
        docs = {k: json.loads(v) for k, v in out.entries.items() if not k.startswith("refkv_source/")}
        want = current_names({k: v for k, v in ref.docs.items() if not k.startswith(LEGACY_SOURCE)})
        assert want["zarr.json"]["attributes"]["refkv_zarrified"].pop("revision") == STORES_REVISION
        assert same(docs, want), root.name
        assert outside_source(out.refs) == outside_source(
            {as_current(k): [("object", ref.origins.get(k, k), 0, n)] for k, n in ref.chunks}), root.name
        # every object of the store referenced whole, or listed as empty; the nodes' documents among them
        stored = files(root)
        assert out.sizes == {k: len(v) for k, v in stored.items()}, root.name
        assert unreferenced(out) == [], root.name
        nodes = [k for k in stored if k.endswith("attributes.json")
                 and k.removesuffix("attributes.json") + "zarr.json" in out.entries]
        assert len(nodes) >= 1, root.name
        for k in nodes:
            assert out.refs[f"refkv_source/objects/{k}"] == [("object", k, 0, len(stored[k]))], (root.name, k)
        accepted += 1
    assert accepted == 17


def test_ignored_keys_are_recorded_under_refkv_source():
    """The listing's recorded ignored keys (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>) are the member
    `ignored` of refkv_source's source metadata, in UTF-8 byte order; a folder marker is not."""
    doc = b'{"dimensions": [4], "blockSize": [2], "dataType": "uint8", "compression": {"type": "raw"}}'
    objects = {"attributes.json": doc, "0": b"x", "1": b"", "é/./x": b"y", "a//0": b"z", "m/": b""}

    def opener(req, timeout=None):  # noqa: ARG001 (urlopen's signature)
        class R(io.BytesIO):
            status = 200

            @override
            def __enter__(self):
                return self

            @override
            def __exit__(self, exc_type, exc_val, exc_tb):
                pass

        if "list-type=2" in req.full_url:
            contents = "".join(f"<Contents><Key>s/{escape(k)}</Key><Size>{len(v)}</Size></Contents>"
                               for k, v in sorted(objects.items()))
            return R(f"<ListBucketResult><IsTruncated>false</IsTruncated>{contents}</ListBucketResult>".encode())
        key = req.full_url.removeprefix("http://h/b/s/")
        a, b = req.headers["Range"].removeprefix("bytes=").split("-")
        return R(objects[key][int(a):int(b) + 1])

    out, _, _ = zarrify_store("http://h/b/s/", fmt="n5", opener=opener)
    own = json.loads(out.entries["refkv_source/zarr.json"])["attributes"]["refkv_zarrified"]["n5"]
    assert own["ignored"] == ["a//0", "é/./x"]
    assert "refkv_source/empty.json" not in out.entries
    assert out.refs == {"0": [("object", "0", 0, 1)],
                        "refkv_source/objects/attributes.json": [("object", "attributes.json", 0, len(doc))]}
    assert own["empty"] == ["1"]


@pytest.mark.parametrize("root", [p for p in STORES if p.name.startswith("n5_reject_")], ids=lambda p: p.name)
def test_rejects_what_the_reference_rejects(root):
    url = URL.format(root.name)
    with pytest.raises(Rejected):
        frozen(str(root), url)
    with pytest.raises(Rejected):
        zarrify(str(root), url=url)


@pytest.fixture(scope="module")
def n5_probes(tmp_path_factory) -> Path:
    """The hostile N5 stores at the tests' sizes (python/tests/ir/gen_n5_probes.py --small)."""
    out = tmp_path_factory.mktemp("n5_probes")
    subprocess.run([sys.executable, "python/tests/ir/gen_n5_probes.py", str(out), "--small"],
                   cwd=Path(__file__).parents[3], check=True, capture_output=True)
    return out


def test_hostile_stores_are_refused_or_zarrified_as_the_reference_does(n5_probes):
    """Each probe store is rejected by both, or gives the reference's hierarchy outside
    refkv_source, and references every object of the store whole or lists it as empty; none takes
    long."""
    seen = 0
    for root in sorted(n5_probes.iterdir()):
        url = URL.format(root.name)
        try:
            _, ref = frozen(str(root), url)
        except Rejected:
            ref = None
        t = time.monotonic()
        try:
            _, out = zarrify(str(root), url=url)
        except Rejected:
            out = None
        assert time.monotonic() - t < 20, root.name
        assert (ref is None) == (out is None), root.name
        seen += 1
        if out is None:
            continue
        assert isinstance(out, StoreIrOutput), root.name
        assert isinstance(ref, StoreOutput), root.name
        docs = {k: json.loads(v) for k, v in out.entries.items() if not k.startswith("refkv_source/")}
        want = current_names({k: v for k, v in ref.docs.items() if not k.startswith(LEGACY_SOURCE)})
        del want["zarr.json"]["attributes"]["refkv_zarrified"]["revision"]
        assert same(docs, want), root.name
        assert outside_source(out.refs) == outside_source(
            {as_current(k): [("object", ref.origins.get(k, k), 0, n)] for k, n in ref.chunks}), root.name
        assert out.sizes == {k: len(v) for k, v in files(root).items()}, root.name
        assert unreferenced(out) == [], root.name
    assert seen == 13


def test_under_a_root_dataset_the_other_objects_are_keys_of_refkv_source():
    """An array has no children: the root dataset's other objects are plain keys under
    refkv_source/objects/ (spec/zarrify/n5.md §6
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/n5.md#6-other-objects>), and an empty
    block is listed as empty on refkv_source's source metadata."""
    for name in ("n5_root_dataset_objects", "n5_root_dataset_empty_block"):
        _, out = zarrify(str(FIXTURES / name), url=URL.format(name))
        assert isinstance(out, StoreIrOutput), name
        assert json.loads(out.entries["zarr.json"])["node_type"] == "array", name
        assert [k for k in out.entries
                if k.endswith("zarr.json") and not k.startswith("refkv_source/")] == ["zarr.json"]
        assert out.sizes == {k: len(v) for k, v in files(FIXTURES / name).items()}, name
        assert unreferenced(out) == [], name
    _, out = zarrify(str(FIXTURES / "n5_root_dataset_objects"), url=URL.format("x"))
    assert isinstance(out, StoreIrOutput)
    size = (FIXTURES / "n5_root_dataset_objects" / "README").stat().st_size
    assert out.refs["refkv_source/objects/README"] == [("object", "README", 0, size)]
