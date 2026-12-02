"""tools/compare.py: §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence> equivalence
with exact integers, and the strict
reading of every archive (spec/bindings/vzip.md, through the independent reader and the writer checks)."""

import io
import re
import sys
import zipfile
from collections.abc import Callable
from pathlib import Path

import compare
import paths
import pytest

from refkv._narrow import string
from refkv.pb import Range, Source

sys.path.insert(0, str(paths.VZIP_CONFORMANCE))
from python_writer import VZipWriter  # the reference writer, whose test hooks build broken archives

from refkv.profiles import convention

URL = "https://data.test/image.tif"


def output(doc: dict) -> dict:
    return {"sources": [URL], "entries": {"zarr.json": ("json", doc), "0/c/0": ("ranges", [[0, 8, 16]])}}


def test_differences():
    big = 2**53 + 1
    cases = [
        ({"shape": [1]}, {"shape": [1]}, True),
        ({"scale": [1]}, {"scale": [1.0]}, True),  # a computed number written either way (§1.3 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#13-arithmetic>)
        ({"fill_value": big}, {"fill_value": big - 1}, False),  # integers exactly: binary64 would equal them
        # an integer against a float: equal only if the float is exactly that integer (§1.1
        # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>)
        ({"fill_value": big}, {"fill_value": float(big)}, False),
        ({"fill_value": big - 1}, {"fill_value": float(big)}, True),
        ({"flag": True}, {"flag": 1}, False),
        ({"a": [1, 2]}, {"a": [2, 1]}, False),
    ]
    for a, b, equal in cases:
        assert (compare.differences(output(a), output(b)) == []) == equal, (a, b)
    other = output({"shape": [1]})
    other["entries"]["0/c/0"] = ("ranges", [[0, 8, 17]])
    assert compare.differences(output({"shape": [1]}), other)


def test_with_exact_integers():
    """The frozen reference's digit strings of integers past 2^53 - 1 in members that hold numbers,
    ND2's `{"int": digits}` tag and the pairs of a record named `int` alone read as the shipped
    code's exact integers and object where it has them; and, in a DICOM IS value's `Value`, an ND2
    XML variant's document and a SAFE document, its integers (as numbers, tags or digit strings)
    that the shipped code writes as text, outside their format's range, as that text."""
    big = 2**64 - 1
    is_ref = [2**31, -(2**40), "12345678901234567"]
    is_ours = ["2147483648", "-0001099511627776", "+0012345678901234567"]
    ref = output({"dataset": {"00181050": {"vr": "UV", "Value": [str(big)]}, "00200013": {"vr": "IS", "Value": is_ref}},
                  "nifti": {"header": {"dim": [str(-big)]}},
                  "u64": {"datatype": {"class": "integer"}, "value": [str(big)]},
                  "b": [{"int": str(-big)}], "c": [["int", {"int": str(big)}]], "f": [["int", 5]],
                  "chunks": {"CustomDataVar|A!": {"x": {"int": "-30"}, "y": 300}}})
    ours = output({"dataset": {"00181050": {"vr": "UV", "Value": [big]}, "00200013": {"vr": "IS", "Value": is_ours}},
                   "nifti": {"header": {"dim": [-big]}},
                   "u64": {"datatype": {"class": "integer"}, "value": [big]},
                   "b": [-big], "c": {"int": big}, "f": {"int": 5},
                   "chunks": {"CustomDataVar|A!": {"x": "-030", "y": "+300"}}})
    assert compare.with_exact_integers(ref, ours)["entries"]["zarr.json"][1] == ours["entries"]["zarr.json"][1]
    assert compare.with_exact_integers(ref, ours)["entries"]["0/c/0"] == ref["entries"]["0/c/0"]
    def safe_root(values: list) -> dict:
        return {"attributes": {"refkv_zarrified": {"profile": "safe", "safe": {"v": values}}}}

    safe = {"sources": [URL], "entries": {"zarr.json": ("json", safe_root([str(big), 12]))}}
    ours_safe = {"sources": [URL], "entries": {"zarr.json": ("json", safe_root([big, "+012"]))}}
    got = compare.with_exact_integers(safe, ours_safe)["entries"]["zarr.json"][1]
    assert got == ours_safe["entries"]["zarr.json"][1]


@pytest.mark.parametrize(("ref", "ours"), [
    ({"d": "12"}, {"d": 12}),  # a string within 2^53 - 1 is no form of an integer
    ({"Software": "12345678901234567890"}, {"Software": 12345678901234567890}),  # a text field written as an integer
    ({"t": {"vr": "LO", "Value": ["12345678901234567890"]}}, {"t": {"vr": "LO", "Value": [12345678901234567890]}}),
    ({"tag": {"vr": "US", "Value": [12]}}, {"tag": {"vr": "US", "Value": ["12"]}}),  # no declared range
    ({"x": 12}, {"x": "12"}),  # outside a ranged value
    ({"is": {"vr": "IS", "Value": ["0012"]}}, {"is": {"vr": "IS", "Value": ["12"]}}),  # two texts
    ({"chunks": {"CustomDataVar|A!": {"x": 8}}}, {"chunks": {"CustomDataVar|A!": {"x": "9"}}}),  # another value
])
def test_with_exact_integers_keeps_other_differences(ref, ours):
    """Any other difference stays, and compare.py reports it."""
    assert compare.differences(compare.with_exact_integers(output(ref), output(ours)), output(ours)) != []


def test_with_exact_integers_keeps_a_safe_node_s_zarr_metadata():
    """A SAFE output's relaxation is its source metadata's alone: a `fill_value` the shipped code
    newly writes as text, `"0"` where the reference has `0`, is reported."""
    def doc(fill: object) -> dict:
        return {"sources": [URL], "entries": {"zarr.json": ("json", {
            "fill_value": fill, "attributes": {"refkv_zarrified": {"profile": "safe", "safe": {"v": 1}}}})}}

    assert compare.differences(compare.with_exact_integers(doc(0), doc("0")), doc("0")) != []


def archive(path: Path, build=None, *, doc: bytes = b'{"zarr_format":3,"node_type":"group"}') -> Path:
    """A zarrifier-like archive at `path`: a document and a reference; `build(w)` adds to it."""
    with open(path, "wb") as fh:
        w = VZipWriter(fh, page_size=1 << 16)
        src = w.source(Source(url=URL))
        w.add_bytes("zarr.json", doc)
        w.add_ranges("0/c/0", [Range(source=src, offset=8, length=16)])
        if build is not None:
            build(w)
        w.close()
    return path


def test_from_vzip(tmp_path):
    out = compare.from_vzip(archive(tmp_path / "a.vzip"))
    assert out == {"sources": [URL], "entries": {"zarr.json": ("json", {"zarr_format": 3, "node_type": "group"}),
                                                 "0/c/0": ("ranges", [[0, 8, 16]])}}


def test_from_vzip_rejects_a_duplicate_json_member(tmp_path):
    with pytest.raises(compare.UnreadableError, match="duplicate member"):
        compare.from_vzip(archive(tmp_path / "a.vzip", doc=b'{"zarr_format":3,"zarr_format":3}'))


def test_from_vzip_rejects_a_changed_reference_body(tmp_path):
    def build(w):
        payload = Range(source=0, offset=0, length=4).encode()
        w._entry("1/c/0", b"not the payload", b"\x76\x7a" + len(payload).to_bytes(2, "little") + payload)

    with pytest.raises(compare.UnreadableError, match="writer requirement: 1/c/0: body"):
        compare.from_vzip(archive(tmp_path / "a.vzip", build))


def test_from_vzip_rejects_an_extra_hidden_entry(tmp_path):
    with pytest.raises(compare.UnreadableError, match=r"writer requirement: entry set differs: extra \['__vz__/x'\]"):
        compare.from_vzip(archive(tmp_path / "a.vzip", lambda w: w.add_hidden("x", b"hidden")))


def test_from_vzip_rejects_a_duplicate_name(tmp_path):
    def build(w):
        w._names.discard("zarr.json")
        w._entry("zarr.json", b'{"zarr_format":3,"node_type":"array"}')

    with pytest.raises(compare.UnreadableError, match=re.escape("duplicate record 'zarr.json'")):
        compare.from_vzip(archive(tmp_path / "a.vzip", build))


def test_from_vzip_rejects_what_the_strict_reader_refuses(tmp_path):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:  # a ZIP file, but not a vzip archive
        z.writestr("zarr.json", "{}")
    (tmp_path / "a.vzip").write_bytes(buf.getvalue())
    with pytest.raises(compare.UnreadableError, match="strict reader: archive error: not a vzip archive"):
        compare.from_vzip(tmp_path / "a.vzip")


def test_at_revision():
    """A frozen reference's root (revision 20 for TIFF, ND2 and CZI, 25 for DICOM, NIfTI, IMS,
    NDPI, SAFE, Zarr v2, N5 and OME-Zarr) reads without its revision, without the members of its source
    metadata the shipped code does not write, and its names (vzip_virtualized, the convention metadata of
    d-v-b/vzip, paths under vzip_source) as the current ones; any other root (another revision,
    another profile's frozen one, no revision, a profile with no twin), or an output without one,
    is unchanged."""
    def root(revision, profile="tiff", own=None):
        prop = {"profile": profile, "version": 0, "revision": revision, "source": {"url": "u"}}
        if revision is None:
            del prop["revision"]
        if own is not None:
            prop[profile] = own
        return {"sources": [], "entries": {"zarr.json": ("json", {"attributes": {"refkv_zarrified": prop}}),
                                           "a": ("bytes", b"x")}}

    def named(revision, profile, legacy, unwritten=()):
        key, node = ("vzip_virtualized", "vzip_source") if legacy else ("refkv_zarrified", "refkv_source")
        cmo = compare.legacy.convention(profile) if legacy else convention(profile)
        prop = {"profile": profile, "version": 0, **({} if revision is None else {"revision": revision}),
                "source": {"url": "u"},
                profile: {"at": f"{node}/x", "list": [f"{node}/y", "z"], **{m: f"{node}/{m}" for m in unwritten}}}
        return {"sources": [], "entries": {
            "zarr.json": ("json", {"attributes": {"zarr_conventions": [cmo, {"uuid": "other"}], key: prop}}),
            "0/zarr.json": ("json", {"attributes": {key: {profile: {"n": 1}}}}),
            f"{node}/zarr.json": ("json", {"attributes": {key: {}}}),
            "a": ("bytes", b"x")}}

    for profile, frozen in compare.REFERENCE_REVISIONS.items():
        assert compare.at_revision(root(frozen, profile)) == root(None, profile), profile
        # the old names read as the current ones, and the members the shipped code does not write dropped
        legacy = compare.at_revision(named(frozen, profile, True, compare.UNWRITTEN.get(string(profile), ())))
        assert compare.without_source(legacy) == compare.without_source(named(None, profile, False))
    kept = {"nifti_version": 1, "header": {}, "scaling": {"slope": 2, "inter": 0}}
    frozen = {**kept, "extender": "AQAAAA==", "extensions": [], "unparsed": "refkv_source/unparsed"}
    assert compare.at_revision(root(25, "nifti", frozen)) == root(None, "nifti", kept)
    for other in (root(28), root(19), root(25), root(20, "zarr2"), root(20, "dicom"),
                  root(20, "ims"), root(20, "nifti", frozen), root(None), root(None, "n5"), root(20, "n5"),
                  {"sources": [], "entries": {}}):
        assert compare.at_revision(other) == other


def test_without_source():
    """The entries under refkv_source and the root's `source.size` go; the others' sources are
    those they use, in order of first use (entries by key), so two outputs whose url sources differ
    only in what refkv_source used, or in order, compare equal."""
    data = {"data": "AAE="}

    def root(**source):
        return ("json", {"attributes": {"refkv_zarrified": {"profile": "zarr2", "source": {"url": "u/", **source}}}})

    a = {"sources": ["u/x", "u/b", "u/a", data], "entries": {
        "r/c/1": ("ranges", [[2, 0, 4], [3, 0, 2]]), "r/c/0": ("ranges", [[1, 0, 4], ["data", "AA=="]]),
        "r/zarr.json": ("json", {}), "refkv_source/objects/x": ("ranges", [[0, 0, 9]]), "zarr.json": root(size=9)}}
    b = {"sources": ["u/a", "u/b", data], "entries": {
        "r/c/0": ("ranges", [[1, 0, 4], ["data", "AA=="]]), "r/c/1": ("ranges", [[0, 0, 4], [2, 0, 2]]),
        "r/zarr.json": ("json", {}), "refkv_source/file": ("ranges", [[0, 0, 9]]), "zarr.json": root()}}
    want = {"sources": ["u/b", "u/a", data], "entries": {
        "r/c/0": ("ranges", [[0, 0, 4], ["data", "AA=="]]), "r/c/1": ("ranges", [[1, 0, 4], [2, 0, 2]]),
        "r/zarr.json": ("json", {}), "zarr.json": root()}}
    assert compare.without_source(a) == want == compare.without_source(b)


def test_without_file_ranges():
    """A DICOM output's `BulkDataURI` values, wherever its documents hold them, and its root's
    members that name bytes of the file read as `true`, so that the shipped code's ranges of
    `refkv_source/file` and the frozen reference's paths under `vzip_source` compare equal; another
    profile's output is unchanged."""
    def out(profile, uri, member):
        dataset = {"7FE00010": {"vr": "OB", "BulkDataURI": uri},
                   "00081115": {"vr": "SQ", "Value": [{"00081199": {"vr": "OB", "BulkDataURI": uri}}]}}
        prop = {"profile": profile, profile: {"dataset": dataset, "pixel_extra": member, "trailing": member,
                                              "pixel_offset_table": True}}
        return {"sources": ["u"], "entries": {"zarr.json": ("json", {"attributes": {"refkv_zarrified": prop}}),
                                              "0/zarr.json": ("json", {"attributes": {"x": {"BulkDataURI": uri}}}),
                                              "0/c/0": ("ranges", [[0, 0, 4]])}}

    shipped = out("dicom", "refkv_source/file?offset=8&length=4", "refkv_source/file?offset=0&length=2")
    frozen = out("dicom", "refkv_source/7FE00010", "refkv_source/trailing")
    assert compare.without_file_ranges(shipped) == compare.without_file_ranges(frozen) == out("dicom", True, True)
    other = out("tiff", "refkv_source/x", "y")
    assert compare.without_file_ranges(other) == other


def test_literal_padding():
    """A NIfTI output's ranges of its zero data source read as literal ranges of their bytes,
    and the source then drops out of `without_source`, as the frozen reference writes it; a data
    source of other bytes, and another profile's output, are unchanged."""
    def out(profile, sources, ranges):
        root = ("json", {"attributes": {"refkv_zarrified": {"profile": profile}}})
        return {"sources": sources, "entries": {"zarr.json": root, "0/c/0": ("ranges", ranges)}}

    zeros, other = {"data": "AAAA"}, {"data": "AAE="}
    padded = out("nifti", ["u", zeros], [[0, 8, 16], [1, 0, 2]])
    literal = out("nifti", ["u", zeros], [[0, 8, 16], ["data", "AAA="]])
    assert compare.literal_padding(padded) == literal
    frozen = out("nifti", ["u"], [[0, 8, 16], ["data", "AAA="]])
    assert compare.without_source(literal) == compare.without_source(frozen)
    for kept in (out("nifti", ["u", other], [[0, 8, 16], [1, 0, 2]]),
                 out("mrc", ["u", zeros], [[0, 8, 16], [1, 0, 2]])):
        assert compare.literal_padding(kept) == kept


def test_unmutated():
    cases = [
        ("lzw_uint8.m3.tif", "lzw_uint8.tif"),
        ("strips_rgb_planar_lzw.ome.m12.tif", "strips_rgb_planar_lzw.ome.tif"),
        ("n5_reject_objects_collision.m7", "n5_reject_objects_collision"),
        ("lzw_uint8.tif", "lzw_uint8.tif"),  # not a mutant
        ("strips_rgb_planar_lzw.ome.tif", "strips_rgb_planar_lzw.ome.tif"),
        ("zarr2_hierarchy", "zarr2_hierarchy"),
    ]
    for name, want in cases:
        assert compare.unmutated(name) == want, name


# An implementation for check(): `fake.py <verdict> <url> <out>` rejects (exit 3), crashes (exit
# 1), or writes a HARNESS.md output whose root declares the profile <verdict>.
FAKE = """
import json, sys
verdict, _url, out = sys.argv[1:]
if verdict == "reject":
    print("rejected: no", file=sys.stderr)
    sys.exit(3)
if verdict.startswith("reject: "):
    print("rejected: " + verdict[8:], file=sys.stderr)
    sys.exit(3)
if verdict == "crash":
    sys.exit("KeyError: 'zarr.json'")
verdict, _, more = verdict.partition("+")  # a profile (none: ""), and a member that makes the output another
attributes = ({KEY: {"profile": verdict}} if verdict else {}) | ({more: 1} if more else {})
root = {"zarr_format": 3, "node_type": "group", "attributes": attributes}
json.dump({"sources": [], "entries": {"zarr.json": {"json": root}}}, open(out, "w"))
""".replace("KEY", repr(compare.CONVENTION_KEY))


def test_corpus_without_the_reference(tmp_path):
    """Every public input of a profile the frozen reference never had compares py with web alone, whatever
    its corpus file says; one of a profile it had, where its corpus file says so."""
    listing = tmp_path / "idr.html"
    listing.write_text("")
    proxy = compare.Proxy(tmp_path, tmp_path / "cache")
    tree = compare.paths.FixtureTree.under(tmp_path)
    items = compare.corpus(proxy, tree, False, False, large=True, idr_listing=str(listing))
    flags = {name: set(rest) for name, _, *rest in items}
    for e in compare.REGISTRY:
        corpus = compare.paths.of(str(e["name"])).corpus
        for _, name, said, _ in compare.corpus_entries(corpus) if corpus.is_file() else []:
            assert flags[f"{e['name']}-{name}"] == {*said, *(["no-ref"] if e["reference"] is None else [])}, name
    assert any(e["reference"] is None for e in compare.REGISTRY)


STRIPS = "reject: only tiled TIFFs are supported; the image at 16 is stored in strips"


@pytest.fixture
def check(tmp_path, monkeypatch) -> Callable[..., dict[str, str]]:
    """`check(ref, py, web)`: compare.check's verdicts of an input that each implementation answers as given
    (web as py by default): a profile, `reject`, `reject: <message>` or `crash`; `why` as proxy.py's
    Failures, as if recorded."""
    fake = tmp_path / "fake.py"
    fake.write_text(FAKE)
    proxy = compare.Proxy(tmp_path, tmp_path / "cache")

    def run(ref: str, py: str, web: str | None = None, *, why: str | None = None) -> dict[str, str]:
        impls = {n: ("json", [sys.executable, str(fake), v])
                 for n, v in (("ref", ref), ("py", py), ("web", py if web is None else web))}
        monkeypatch.setattr(proxy, "unavailable", lambda _url: why)
        verdicts = compare.check(("x", proxy.remote("https://x.test/a")), impls, tmp_path, proxy)["verdicts"]
        return {n: v[0] for n, v in verdicts.items()}

    return run


def test_check(check):
    """An input of a profile the reference had, against it; one its server did not serve, not compared
    unless every implementation read it."""
    every = ("ref", "py", "web")
    assert check("tiff", "tiff") == dict.fromkeys(every, "equivalent")
    assert check("reject", "reject") == dict.fromkeys(every, "rejects")
    assert check("crash", "crash") == dict.fromkeys(every, "CRASHED")
    down = "https://x.test/a: TimeoutError"
    assert check("crash", "crash", why=down) == dict.fromkeys(every, "UNAVAILABLE")
    assert check("reject", "reject", why="https://x.test/a: HTTPError 404") == dict.fromkeys(every, "UNAVAILABLE")
    assert check("tiff", "tiff", why=down) == dict.fromkeys(every, "equivalent")


def test_check_leaves_the_reference_out(check):
    """Of an input the others read with a profile it never had, which it rejects or crashes on; and of one it
    rejects for a feature it lacks: py with web alone."""
    for ref, others in (("reject", "hdf5"), ("crash", "hdf5"), ("crash", "zarr3"), (STRIPS, "tiff")):
        assert check(ref, others) == {"ref": "LEFT OUT", "py": "equivalent", "web": "equivalent"}, ref


def test_left_out():
    """The reason, with what the reference said; and the results that are its verdict."""
    def ok(*profiles: str | None) -> list[tuple[str, object]]:
        return [("ok", {"entries": {"zarr.json": ("json", {"attributes": {compare.CONVENTION_KEY: {"profile": p}}})}
                        if p else {}}) for p in profiles]

    strips = ("rejected", "rejected: only tiled TIFFs are supported; the image at 16 is stored in strips")
    crash = ("crashed", "Traceback\n  File x\nKeyError: 'zarr.json'")
    never = "it never had the profile"
    cases = [
        (("rejected", "rejected: no"), ok("hdf5", "hdf5"), f"{never} hdf5; it rejected: rejected: no"),
        (("rejected", "rejected: no"), ok("hdf5"), f"{never} hdf5; it rejected: rejected: no"),  # the rule of old
        (("rejected", "rejected: no"), ok(None, None), None),  # an output that declares no profile
        (("rejected", "rejected: no"), ok("hdf5", None), None),
        (("rejected", "rejected: no"), ok("bogus", "bogus"), None),
        (crash, ok("zarr3", "zarr3"), f"{never} zarr3; it crashed: KeyError: 'zarr.json'"),
        (strips, ok("tiff", "tiff"), f"it lacks {compare.LACKS[0][2]}; it rejected: {strips[1]}"),
        (("ok", {}), ok("hdf5", "hdf5"), None),  # it reads the input
        (("rejected", "rejected: no"), [], None),
        (("rejected", "rejected: no"), [*ok("hdf5"), ("rejected", "no")], None),  # the others disagree
        (("rejected", "rejected: no"), ok("hdf5", "tiff"), None),  # one reads it with a profile it had
        (crash, ok("hdf5"), None),  # no two others to compare with each other
        (crash, ok(None, None), None),
        (crash, ok("hdf5", None), None),
        (crash, ok("tiff", "tiff"), None),
        (strips, ok("tiff"), None),
        (strips, ok("tiff", "ndpi"), None),
        (strips, ok("ndpi", "ndpi"), None),
        (("rejected", "rejected: only tiled TIFFs are read here"), ok("tiff", "tiff"), None),
        (("crashed", strips[1]), ok("tiff", "tiff"), None),
    ]
    for ref, others, want in cases:
        assert compare.left_out(ref, others, served=True) == want, (ref, others)
    assert compare.left_out(crash, ok("zarr3", "zarr3"), served=False) is None


def test_check_an_output_that_declares_no_profile(check):
    """It fails under a verdict of its own, though py and web agree on it: whether the reference reads the input,
    rejects it, for a feature it lacks too, or crashes on it, or its server did not serve it. One that does not
    declare it fails beside one that does, and the reference's own output is not held to it."""
    both = {"py": "UNDECLARED", "web": "UNDECLARED"}
    for ref in ("tiff", "reject", STRIPS, "crash"):
        got = check(ref, "")
        assert {n: got[n] for n in both} == both, ref
        assert got["ref"] == {"tiff": "equivalent", "crash": "CRASHED"}.get(ref, "rejects"), ref
    why = "https://x.test/a: TimeoutError"
    assert check("crash", "", why=why) == {"ref": "UNAVAILABLE", **both}
    assert check("tiff", "", "tiff")["py"] == "UNDECLARED"
    assert check("", "tiff")["ref"] != "UNDECLARED"


def test_undeclared():
    """What is missing, by implementation; not of the reference, a rejection or a crash."""
    def ok(root: object) -> tuple[str, object]:
        return "ok", {"entries": {} if root is None else {"zarr.json": ("json", root)}}

    declared = {"attributes": {compare.CONVENTION_KEY: {"profile": "hdf5"}}}
    assert compare.undeclared({"py": ok(declared), "web": ("crashed", "x"), "other": ("rejected", "x")}) == {}
    got = compare.undeclared({"ref": ok(None), "py": ok(None), "web": ok({"attributes": {"ome": {}}})})
    assert list(got) == ["py", "web"]
    assert got["py"] == "the archive has no root zarr.json, which would declare the profile"
    assert got["web"] == "the root's attributes have no refkv_zarrified with a profile of the registry"
    raw: tuple[str, object] = ("ok", {"entries": {"zarr.json": ("ranges", [])}})
    assert "not stored as a JSON document" in compare.undeclared({"py": raw})["py"]
    for attributes in ({compare.LEGACY_KEY: {"profile": "tiff"}}, {compare.CONVENTION_KEY: {"profile": ""}},
                       {compare.CONVENTION_KEY: {"profile": "bogus"}}, {compare.CONVENTION_KEY: {}},
                       {compare.CONVENTION_KEY: {"profile": ["tiff"]}},
                       *({compare.CONVENTION_KEY: {"profile": e["name"]}} for e in compare.REGISTRY
                         if e["kind"] == "layout")):
        assert list(compare.undeclared({"py": ok({"attributes": attributes})})) == ["py"], attributes


def test_main_reports_the_inputs_the_reference_is_left_out_of(tmp_path, monkeypatch, capsys):
    """They do not fail the run, and are counted, named and explained; a rejection that is a verdict fails it."""
    fake = tmp_path / "fake.py"
    fake.write_text(FAKE)
    (tmp_path / "in" / "tiff").mkdir(parents=True)
    (tmp_path / "in" / "tiff" / "a.tif").write_bytes(b"II*")

    monkeypatch.setenv("HF_ENDPOINT", "https://x.test")  # compare.main sets its own, which is undone with it

    def main(ref: str, others: str) -> tuple[int, str]:
        monkeypatch.setattr(compare, "BUILTIN", {n: ("json", [sys.executable, str(fake), v])
                                                 for n, v in (("ref", ref), ("py", others), ("web", others))})
        code = compare.main([str(tmp_path / "out"), "--fixtures", str(tmp_path / "in")])
        return code, capsys.readouterr().out

    code, said = main(STRIPS, "tiff")
    assert code == 0
    assert re.search(r"^ref +1 LEFT OUT$", said, re.MULTILINE)
    assert "      ref: it lacks images in strips" in said
    assert "1 inputs with the reference left out, the others compared with each other alone: fixture-a\n" in said
    code, said = main("reject", "")
    assert code == 1
    assert re.search(r"^py +1 UNDECLARED$", said, re.MULTILINE)
    assert "      py: the root's attributes have no refkv_zarrified with a profile of the registry" in said
    assert "      py: DIVERGES: ref rejected, this one ok" in said
    assert "left out" not in said
    with monkeypatch.context() as m:  # an input whose server failed, which only the reference did not read
        m.setattr(compare.Proxy, "unavailable", lambda _proxy, _url: "https://x.test/a: TimeoutError")
        code, said = main("crash", "")
        assert code == 1
        assert "1 inputs not compared: their server did not serve them (x.test)" in said
        assert re.search(r"^1 inputs, 1 with a divergence, a crash or an output that declares", said, re.MULTILINE)
        assert main("crash", "tiff")[0] == 0
        assert "1 inputs not compared" in main("crash", "crash")[1]  # one input, though three verdicts
        m.setattr(compare, "BUILTIN", {n: ("json", [sys.executable, str(fake), v])
                                       for n, v in (("py", ""), ("web", "crash"))})
        assert compare.main([str(tmp_path / "out"), "--fixtures", str(tmp_path / "in")]) == 1
        assert "1 inputs not compared" in capsys.readouterr().out  # though its first verdict is UNDECLARED
    code, said = main("reject: unsupported compression 7", "tiff")
    assert code == 1
    assert "left out" not in said


def test_check_a_crash_on_a_profile_the_reference_had(check):
    assert check("crash", "tiff") == {"ref": "CRASHED", "py": "DIVERGES", "web": "DIVERGES"}


def test_check_a_crash_on_an_input_that_was_not_served(check):
    """The server's failure may be what it crashed of: its result stands."""
    why = "https://x.test/a: TimeoutError"
    assert check("crash", "hdf5", why=why) == dict.fromkeys(("ref", "py", "web"), "UNAVAILABLE")


def test_check_a_rejection_that_is_not_listed(check):
    """Another message, and a listed one of another profile than the others read the input with."""
    fails = {"ref": "rejects", "py": "DIVERGES", "web": "DIVERGES"}
    assert check("reject: unsupported compression 7", "tiff") == fails
    assert check(STRIPS, "ndpi") == fails


def test_check_where_the_others_disagree(check):
    """One of them reads the input and the other does not: against the reference. Both read it, and not
    alike: with it left out, against each other."""
    for ref, py in (("crash", "hdf5"), ("reject", "hdf5"), (STRIPS, "tiff")):
        assert "LEFT OUT" not in check(ref, py, "reject").values()
        assert "DIVERGES" in check(ref, py, "reject").values()
        assert check(ref, py, f"{py}+other") == {"ref": "LEFT OUT", "py": "equivalent", "web": "DIVERGES"}


def test_lacks():
    """Each feature the reference is said to lack is of a profile it had, and its change is recorded."""
    for name, start, reason in compare.LACKS:
        assert name in compare.REFERENCE_REVISIONS
        assert start.startswith("rejected: ")
        change = re.search(r"formats/[\w/-]+\.md(?=\))", reason)
        assert change is not None
        assert (compare.paths.ROOT / change.group()).is_file()
