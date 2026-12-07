"""No bound reads around: each resource bound an input can pass is a budget, which refuses the input
past it, naming the limit (`BudgetExceeded`), and an input read with that limit raised reads in full
(spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>). No
bound's value changes how an input is parsed or described: a part is never marked unread, left out,
held as bytes in place of its decoding, or set aside, nor a walk stopped or a link not followed, to
stay within one.

The checks below are of two kinds. A source scan: the spec has no list of bounds read around, and
none of the markers of a bound that reads around (named one by one in `MARKERS`, `READ_AROUND`) is
left in the code. And inputs built here that no fixture holds, each past a bound that a format read
around, read with the limit at its default and raised. The inputs past a format's own budget that a
fixture holds are python/tests/ir/test_format_budgets.py's `CASES`, which each new budget needs.

`MARKERS` and `READ_AROUND` name formats' files and limits one by one: a record of the bounds that
read around when this test was written, kept as a check that none comes back. A rule that names no
format (each limit of a source model a budget, or marked as what else it is) would replace
`READ_AROUND` once the source models can say so."""

import json
import shutil

import paths
import pytest

from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.zarrify import zarrify

ROOT = paths.ROOT
CORE = ROOT / "rust" / "refkv-core" / "src"
PYTHON = ROOT / "python" / "src" / "refkv"

# a marker of a bound that reads around, by the file it is in: each a text that the bound's code or
# its spec has while the bound reads around, and that a budget in its place has not
MARKERS: list[tuple[str, str, str]] = [
    # (file, text, the bound)
    ("rust/refkv-core/src/formats/hdf5/file.rs", "const READ_STRINGS",
     "an HDF5 dataset of strings past 2^20 strings recorded unread, whatever hdf5.max_strings"),
    ("rust/refkv-core/src/formats/hdf5/file.rs", "const READ_STORAGE",
     "an HDF5 dataset of strings or references past 2^26 bytes recorded unread, whatever hdf5.max_storage_bytes"),
    ("rust/refkv-core/src/formats/hdf5/masks.rs", "const SKIPPED_READ",
     "an HDF5 dataset's deflate-skipped chunks past 2^26 bytes: Adler-32s unread, the dataset not presented"),
    ("rust/refkv-core/src/formats/hdf5/project.rs", "at_defaults",
     "an HDF5 store's linked file not presented within the default limits: the link not followed"),
    ("rust/refkv-core/src/infra/json.rs", "fn parse_omissible",
     "a store's document below its root past 2^24 bytes or 256 levels left out, whatever json_bytes/json_depth"),
    ("rust/refkv-core/src/formats/zarr_stored.rs", "MAX_SHARD_INDEXES",
     "a Zarr v3 array's shard indexes past 2^24 bytes: its units stay its shards"),
    ("rust/refkv-core/src/formats/zarr_stored.rs", "serde_json::from_str(&v.text()).ok()",
     "a codec's parameters nested past serde_json's 128 levels dropped from the stored description"),
    ("rust/refkv-core/src/formats/safetensors/plan.rs", "unwrap_or(J::Null)",
     "a safetensors store's configuration nested past serde_json's 128 levels written as null"),
    ("rust/refkv-core/src/formats/nd2/mod.rs", "SOURCE_DEPTH",
     "an ND2 source-metadata chunk past 100 levels kept as bytes, whatever nd2.lv_depth"),
    ("rust/refkv-core/src/infra/xml.rs", "pub const MAX_XML_DEPTH",
     "an ND2 XML chunk past 100 levels kept as bytes"),
    ("rust/refkv-core/src/formats/dicom/elements.rs", "SOFT_DEPTH",
     "a DICOM sequence of defined length past 64 levels kept as bytes, whatever dicom.max_depth"),
    ("rust/refkv-core/src/formats/tiff/mod.rs", "self.depth >= 4",
     "a TIFF tree's SubIFDs past depth 4 not read, whatever max_depth"),
    ("rust/refkv-core/src/formats/tiff/mod.rs", "f.depth < 4",
     "a TIFF tree's SubIFDs past depth 4 not read, whatever max_depth"),
    ("rust/refkv-core/src/formats/tiff/mod.rs", "length > 1 << 24",
     "a Micro-Manager summary past 2^24 bytes: the file read as a plain TIFF"),
    ("rust/refkv-core/src/formats/ndpi/mod.rs", "MAX_FRAME_READ",
     "an NDPI strip whose JPEG frame header is not within 2^20 bytes taken as one range"),
    ("rust/refkv-core/src/formats/lif/mod.rs", "const MAX_BLOCKS",
     "a LIF file's walk of memory blocks stopped at 2^20, the rest held as its tail"),
    ("rust/refkv-core/src/formats/lif/mod.rs", "let limit = (1u64 << 22).saturating_add(self.size.saturating_mul(4));",
     "a LIF image past its own chunk-map bound described with no grid, whatever rows"),
    ("rust/refkv-core/src/formats/grib/meta.rs", "MAX_PARALLELS",
     "a GRIB Gaussian grid past 8192 parallels not presented"),
    ("rust/refkv-core/src/formats/grib/mod.rs", "scan(&rules::defaults(",
     "a GRIB index's listed offset checked within the default limits, whatever the caller's, and set aside"),
    ("rust/refkv-core/src/formats/nifti/mod.rs", "const SCAN",
     "a gzipped NIfTI's extensions past 1 MiB of the chain left out"),
    ("rust/refkv-core/src/infra/gz.rs", "const MAX_WINDOW",
     "a gzip stream that does not inflate its first bytes within 16 MiB taken to end there"),
    ("python/src/refkv/formats/hdf5/virtualizarr.py", 'raise Rejected(f"an HDF5 file whose presentation',
     "the HDF5 VirtualiZarr layout past its budget refused as the layout's choice, and refkv's own output written"),
]

# a format's limits that read around while they are no budget (rust/refkv-core/src/formats/<f>/
# schema.json): each is a budget, under `budgets`, or no limit of the format at all
READ_AROUND: dict[str, list[str]] = {
    "czi": ["max_walk", "max_xml", "max_header", "max_events", "max_event_bytes", "max_decode"],
    "grib": ["max_index"],
    "hdf5": ["walk_elements", "walk_collections"],
    "ims": ["walk_objects", "walk_depth", "walk_elements", "walk_collections"],
    "mp4": ["max_group"],
    "nd2": ["xml_depth", "source_budget", "source_room"],
    "ndpi": ["max_depth", "max_tries", "max_decode", "eager_decode"],
    "npy": ["max_inflated_header"],
    "qptiff": ["max_depth", "max_tries", "max_decode", "eager_decode"],
    "tiff": ["max_depth", "max_tries", "max_decode", "eager_decode"],
}

# the words a bound that reads around is stated with, in code and in the documents
PHRASE = "whatever the caller"


def deep(levels: int) -> object:
    """A JSON value of arrays nested `levels` deep, an object at the bottom."""
    value: object = {"bottom": 1}
    for _ in range(levels):
        value = [value]
    return value


def document(entries: dict, key: str) -> dict:
    """The output's JSON document `key`, which the output holds as bytes."""
    value = entries[key]
    assert isinstance(value, bytes), key
    return json.loads(value)


def test_the_spec_lists_no_bound_read_around():
    """spec/zarrify.md §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits> has
    no "Bounds read around": no bound is one."""
    assert "Bounds read around" not in (ROOT / "spec" / "zarrify.md").read_text()


def test_no_marker_of_a_bound_read_around_is_left():
    """None of the markers of a bound that reads around is in its file."""
    left = [f"{file}: {text!r} ({bound})" for file, text, bound in MARKERS if text in (ROOT / file).read_text()]
    assert left == []


def test_no_code_or_document_states_a_bound_read_around():
    """No source of the core or of Python, and no format's or spec's document, says a bound holds
    "whatever the caller's" limits (the change notes, a record of what was, aside)."""
    places = [*CORE.rglob("*.rs"), *PYTHON.rglob("*.py"), *(ROOT / "formats").glob("*/*.md"),
              *(ROOT / "spec").glob("*.md")]
    found = sorted(str(p.relative_to(ROOT)) for p in places if PHRASE in p.read_text())
    assert found == []


def test_each_limit_that_reads_around_is_a_budget():
    """Each format's limit that read around is a budget the caller sets, or no limit of the format."""
    wrong = {}
    for profile, names in READ_AROUND.items():
        model = json.loads((CORE / "formats" / profile / "schema.json").read_text())
        left = [n for n in names if n in model.get("limits", {}) and n not in model.get("budgets", {})]
        if left:
            wrong[profile] = left
    assert wrong == {}


def test_hdf5_strings_past_the_default_refuse_and_raised_read_in_full(tmp_path):
    """An HDF5 dataset of more strings than `hdf5.max_strings`'s default is `BudgetExceeded` naming
    it, and with the limit raised it is read and presented."""
    h5py = pytest.importorskip("h5py")
    path = tmp_path / "s.h5"
    with h5py.File(path, "w") as f:
        # one chunk never written: the strings count by the shape, before any is read
        f.create_dataset("s", shape=(2**20 + 1,), dtype=h5py.string_dtype(), chunks=(2**20 + 1,))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(path))
    assert e.value.limit == "hdf5.max_strings"
    assert "s/zarr.json" in dict(zarrify(str(path), limits={"hdf5.max_strings": 2**21}).mapping)


def test_an_hdf5_linked_file_past_a_default_refuses_and_raised_is_followed(tmp_path):
    """A file an external link names whose strings are past `hdf5.max_strings`'s default is
    `BudgetExceeded` naming it, not a link left unfollowed, and raised, the link is followed."""
    h5py = pytest.importorskip("h5py")
    with h5py.File(tmp_path / "b.h5", "w") as f:
        f.create_dataset("s", shape=(2**20 + 1,), dtype=h5py.string_dtype(), chunks=(2**20 + 1,))
    with h5py.File(tmp_path / "a.h5", "w") as f:
        f["b"] = h5py.ExternalLink("b.h5", "/")
    a, scope = str(tmp_path / "a.h5"), str(tmp_path)
    with pytest.raises(BudgetExceeded) as e:
        zarrify(a, scope=scope)
    assert e.value.limit == "hdf5.max_strings"
    raised = dict(zarrify(a, scope=scope, limits={"hdf5.max_strings": 2**21}).mapping)
    assert "b/zarr.json" in raised
    assert "b/s/zarr.json" in raised


@pytest.mark.parametrize("version", [2, 3])
def test_a_zarr_document_past_the_default_depth_refuses_and_raised_is_presented(tmp_path, version):
    """A Zarr store's node below its root whose document nests past `json_depth`'s default (a v3
    group's `zarr.json`, a v2 array's `.zattrs`) is `BudgetExceeded` naming it, not a node left out,
    and with the limit raised it is presented with its attributes."""
    attributes = {"deep": deep(300)}
    (tmp_path / "a").mkdir()
    if version == 3:
        group = {"zarr_format": 3, "node_type": "group", "attributes": {}}
        (tmp_path / "zarr.json").write_text(json.dumps(group))
        (tmp_path / "a" / "zarr.json").write_text(json.dumps({**group, "attributes": attributes}))
    else:
        array = {"zarr_format": 2, "shape": [2], "chunks": [2], "dtype": "<u1", "compressor": None,
                 "fill_value": 0, "order": "C", "filters": None}
        (tmp_path / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
        (tmp_path / "a" / ".zarray").write_text(json.dumps(array))
        (tmp_path / "a" / ".zattrs").write_text(json.dumps(attributes))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(tmp_path))
    assert e.value.limit == "json_depth"
    out = dict(zarrify(str(tmp_path), limits={"json_depth": 512}).mapping)
    presented = document(out, "a/zarr.json")["attributes"]
    if version == 2:  # a v2 node's attributes are its convention's (formats/zarr2/spec.md)
        presented = presented["refkv_zarrified"]["zarr2"]["attributes"]
    assert presented["deep"] == attributes["deep"]


def test_a_codec_configuration_past_128_levels_is_described_as_written(tmp_path):
    """A Zarr v2 array's filter that refkv's codecs do not name, its configuration nested deeper than
    128 levels and within `json_depth`'s default, keeps that configuration in the stored arrays'
    description."""
    parameters = {"id": "refkv_test_filter", "deep": deep(140)}
    array = {"zarr_format": 2, "shape": [2], "chunks": [2], "dtype": "<u1", "compressor": None,
             "fill_value": 0, "order": "C", "filters": [parameters]}
    (tmp_path / ".zgroup").write_text(json.dumps({"zarr_format": 2}))
    (tmp_path / "x").mkdir()
    (tmp_path / "x" / ".zarray").write_text(json.dumps(array))
    stored = json.loads(read(str(tmp_path)).ir.stored_arrays_json())
    assert json.dumps(parameters["deep"]) in json.dumps(stored)


def test_a_safetensors_configuration_past_128_levels_is_presented_as_written(tmp_path):
    """A safetensors store's configuration nested deeper than 128 levels, and within `json_depth`'s
    default, is presented as written, not as null."""
    store = tmp_path / "model"
    shutil.copytree(paths.fixture("safetensors/st_store_model"), store)
    config = {"deep": deep(140)}
    (store / "config.json").write_text(json.dumps(config))
    root = document(dict(zarrify(str(store)).mapping), "zarr.json")
    configs = root["attributes"]["refkv_zarrified"]["safetensors"]["configs"]
    assert [c.get("config") for c in configs] == [config]
