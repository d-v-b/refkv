"""SAFE through the IR (refkv.zarrify, the Rust core natively): the directory form as a store
run, whose output references ranges of its band files and data sources, and the zip form as a
file run. Equivalence with the frozen reference is compare.py's; the IR and every rejection are
rust/refkv-core/tests/safe.rs's."""

import re
from typing import Any

import paths
import pytest
from ir_helpers import unreferenced
from outputs import zarrified as zarrify  # the profile output, not the store

from refkv.build import read
from refkv.host import object_url
from refkv.zarrify import Rejected

FIXTURES = paths.of("safe").fixtures
URL = "https://data.test/safe/{}"


def test_both_forms_through_the_ir():
    # the directory form: one url source per object used (the band files, and under
    # refkv_source/objects/ every other object that is not empty), in order of first use, each
    # pinning its size; then the data sources
    d = FIXTURES / "safe_l1c"
    fmt, out = zarrify(str(d), url=URL.format("safe_l1c/"))
    assert fmt == "safe"
    assert out.store
    urls, data, refs = out.table()
    firsts = []
    for k in sorted(refs, key=str.encode):
        for r in refs[k]:
            if isinstance(r, tuple) and r[0] < len(urls) and r[0] not in firsts:
                firsts.append(r[0])
    assert firsts == list(range(len(urls)))
    assert all(u.startswith(URL.format("safe_l1c/")) for u in urls)
    assert data
    assert {object_url(out.url, k): n for k, n in out.sizes.items() if object_url(out.url, k) in urls} == \
        {u: (d / u[len(out.url):]).stat().st_size for u in urls}
    assert unreferenced(out) == []
    assert out.summary["form"] == "store"
    # the zip form: source 0 the file, then the data sources; the same hierarchy
    z = FIXTURES / "safe_l1c.SAFE.zip"
    fmt, zout = zarrify(str(z), url=URL.format(z.name))
    assert fmt == "safe"
    assert not zout.store
    assert zout.summary["form"] == "zip"
    assert {k for k in zout.bytes_entries if not k.startswith("refkv_source/")} == \
        {k for k in out.bytes_entries if not k.startswith("refkv_source/")}


def test_a_product_the_core_refuses_is_rejected():
    with pytest.raises(Rejected, match=re.escape("the root has both MTD_MSIL1C.xml and MTD_MSIL2A.xml")):
        zarrify(str(FIXTURES / "safe_reject_two_mtd"), url=URL.format("x/"))


def test_a_zip_file_the_core_refuses_is_rejected():
    with pytest.raises(Rejected, match="a zip entry is encrypted"):
        zarrify(str(FIXTURES / "safe_reject_zip_encrypted.SAFE.zip"), url=URL.format("x.SAFE.zip"))


def is_xml(key: str) -> bool:
    """An XML document of a product, as the profile reads one: by its key."""
    return key == "manifest.safe" or key.endswith((".xml", ".xsd"))


@pytest.mark.parametrize("path", sorted(p for p in FIXTURES.iterdir() if p.is_dir() and "reject" not in p.name),
                         ids=lambda p: p.name)
def test_a_plain_run_reads_only_the_xml_documents_the_description_needs(path):
    """formats/safe/spec.md §8.2
    <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#82-objects-and-reading>: of the
    directory form's XML documents, `zarrify` reads the product and tile metadata alone, which
    the description parses, and holds those two; the output references every document whole, so
    needs none of the others' bytes. `read`, which describes the product in full, reads every XML
    document whole and holds each one."""
    _, out = zarrify(str(path))
    with read(path) as parsed:
        d: Any = parsed.description
    documents = {o["key"] for o in d["objects"] if is_xml(o["key"]) and o["size"] > 0 and not o["marker"]}
    bands = {b["key"] for b in d["bands"]}
    summary: Any = out.summary
    assert summary["reads"]["objects"] == 2 + len(bands)
    assert summary["heldXml"] == 2
    assert {o["key"] for o in d["objects"] if o["held"]} == documents - bands
