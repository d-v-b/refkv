"""How the layout `refkv.experimental-virtualizarr` presents an HDF5 or netCDF-4 input, as VirtualiZarr 2.8.0's
`HDFParser` does (`virtualizarr/parsers/hdf/hdf.py`).

**HDF5 and netCDF-4** (`HDFParser`): every group and dataset the HDF5 convention presents at its
path (`refkv.build.hdf5_hierarchy`, made from the parser's description: no output of refkv's),
and again at each other path HDF5 reaches it by, as `HDFParser` follows every link: a group's
soft links and its hard links to an object presented elsewhere (the HDF5 convention's `_LINKS`,
formats/hdf5/spec.md §2.3 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#23-links>,
which the layout does not write) each present their target there, a group with everything below
it. Each array has its `dimension_names` as `HDFParser` names a dataset's axes (`_dataset_dims`),
from the parser's description (§8.7
<https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>, `_axes`): an
axis `DIMENSION_LIST` attaches one dimension scale to is named by the scale's path, an axis of a
dataset that is itself a dimension scale (as h5py tells one, `_scale`) by the dataset's path, and any other axis
`phony_dim_<axis>`, its place among the dataset's axes; a path is taken from `/`, with the path of
the group the array is presented in removed from its start as text, and then a `/` (so a scale in
a group beside it named with that group's name as a prefix loses that prefix too, as in
`HDFParser`). An array a link presents takes the names the group it is presented in gives, and
the path the link gives it where it is a dimension scale. A scalar's are `[]`. Attributes are the
source's, as `coding.hdf5_attributes` gives them,
without the bookkeeping `HDFParser` hides (`CLASS`, `NAME`, `DIMENSION_LIST`, `REFERENCE_LIST`,
`_Netcdf4Dimid`, `_Netcdf4Coordinates`, `_nc3_strict`, `_NCProperties`) nor any whose value is
`"DIMENSION_SCALE"`; an array of one element is that element, an array of fixed-length strings a
list of strings, a null attribute `""`, and a numeric dataset's `_FillValue` is encoded as xarray's
`FillValueCoder` encodes it (a float as the Base64 of its binary64). A fixed-length string
dataset, which refkv's own output holds as uint8 with a trailing axis of its bytes, is a
`null_terminated_bytes` array without that axis, its chunks at the keys the shorter grid gives
them, as `HDFParser` presents it through numpy's `S<n>`; `vlen-utf8` gets its empty
configuration.

Where `HDFParser`'s presentation is a defect rather than a contract, the layout keeps refkv's:

- a soft link that reaches no node presents nothing, where `HDFParser` fails on the file: one
  whose path names nothing, or that follows more than 16 links (as HDF5 follows at most 16 soft
  links in a path; the convention records a second hard link as it does a soft one, so one along
  the path counts too); and a link to a group that holds a group the walk is in (so that following
  it would present that group again below itself) is not followed, where `HDFParser` follows it
  until Python's recursion limit;
- an external link presents what the HDF5 convention presents for it (nothing for a file, and its
  target for a store, §8.6 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>,
  whose own links are not followed), where `HDFParser` presents its target with chunk references
  into the file it parses, not the target's;
- a link to an object the HDF5 convention does not present (one whose own path is not a node
  name, as under a group named `__g`, §2.2 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>)
  presents nothing, nor does a link that would take the name of a group's member, or the root's
  `refkv_source`, or the name of another link of the group as the convention records it; a link
  whose name is not valid UTF-8, on which `HDFParser` fails, is presented by the name the HDF5
  convention records for it (`Name`, §11
  <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#11-source-metadata-as-json>);
- an axis `DIMENSION_LIST` attaches more than one dimension scale to, of a dataset that is not
  itself one, on which `HDFParser` fails, has the name the HDF5 convention gives it (its first scale's link name, §3
  <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#3-datasets>), as does an axis whose
  `DIMENSION_LIST` does not read, is not one entry an axis (which `HDFParser` reads as far as it
  goes), or attaches a scale no path reaches or one whose path is not valid UTF-8, a dataset whose
  own path is not, and an array an external link presents (§8.6
  <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>);
- a dimension scale of more than one path (it, or a group above it, has more than one hard link)
  is named by its canonical path (names in byte
  order, §2.2 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>), where h5py
  names it by HDF5's search of the file, which takes a group's links in the order the group stores
  them: by name in a group of the original format, as the canonical path does, but by creation
  order or a hash in one of the newer, which the description does not record;
- an input whose links would present or walk more than `hdf5.layout_work` times what its own nodes
  and links do (keys, values and steps, `_Budget`), or `FLOOR` where more, passes that budget, as
  one whose links would present a node deeper than `hdf5.layout_depth` groups (and than its own
  nodes) passes that one:
  `BudgetExceeded`, read with the budget raised; `HDFParser` presents every copy, however many;

- the chunks of variable-length strings, which `HDFParser` reads at parse time and inlines;
- refkv's chunk grid, where refkv splits a large contiguous dataset into chunks within its
  payload limit or `HDFParser` trims an oversized chunk, and the `numcodecs.zlib` level (refkv
  writes 1; a decoder ignores it, and the IR does not hold the filter's client data);
- a one-element array of fixed-length strings on a dataset with dimension names is its string,
  where `HDFParser` keeps a list: refkv's own output writes such an attribute as its element
  (hdf5.md §6 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#6-attributes>), and its
  source metadata does not say which it was;
- the datasets refkv does not present (formats/hdf5/spec.md §7.4
  <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#74-what-is-not-presented>), such
  as a fixed-length string dataset whose fill value is not one byte repeated;
- an empty fixed-length string attribute is `""`, not `HDFParser`'s `" "`.

**The option `links_and_references`** (`OPTIONS`) is `HDFParser`'s, false by default. True presents
links and object references under the draft Links and Object References convention and the ref
convention, as `HDFParser(links_and_references=True)` does, from what the HDF5 convention records
of them (`_LINKS`, `_DTYPE`, `_REFERENCE_FIELDS`, `_REFERENCE`, and a group's `external_links`, §2.3
<https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#23-links> and §5
<https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#5-object-references>):

- each node is presented at its own path alone: a group's soft links, its hard links to an object
  presented elsewhere, and its external links (type 64) are its attribute `links_references`,
  `{"links": {name: {"ref": {"node": path}}}}`, the path relative to the group (a relative soft
  link's as written), with the file of an external link as `uri`, resolved against the input's
  URL and percent-encoded, its dot segments removed (where `HDFParser` writes the URL it was given
  and the name as they are, and joins them as text, which an input at the root of a bucket or
  host makes another); a node an external link presents (an input read as a store, §8.6
  <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>) is not presented;
- a dataset of object references has its targets' paths relative to it, a null reference the
  empty string, and `links_references: {"references": true}`; a compound's reference members are
  repacked the same way, each as wide as its longest path, and are named in `links_references`;
- an attribute that holds an object reference, or an array of them, is a ref convention object
  (`{"ref": {"node": path}}`, relative to its node, None for a null reference), or a list of them;
- each node that has any of these lists the conventions in `zarr_conventions`, as `HDFParser` does.

Where the two still differ: of an object's hard links, the one presented as its node is its
canonical path (names in byte order), and a reference names its target by that path (§2.2
<https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>), where the
node is presented, where `HDFParser` names it by whichever of its paths HDF5 reports (h5py's
`name`), which can be one of its links, and takes the first of an object's names in h5py's order (creation
order in a group that tracks it, as netCDF-4's do); a reference to no object the HDF5 convention
walks is the empty string, and such an attribute None, as is a reference attribute of a null
dataspace, which the HDF5 convention does not tell from a null reference (`HDFParser`: `""`); a
dataset of references, and a compound of them, keeps refkv's chunk grid (as variable-length
strings do); a compound's fill value has its texts empty, where `HDFParser`'s
(its `None`, which zarr-python makes `"0"` for a text member) does not; and a link `HDFParser`
would leave out, or present as a node, is a link: one `drop_variables` names, a second hard link
to an object `drop_variables` drops by its canonical name, one to a variable it drops as a
dimension without data, and, given a `group`, a second hard link in it to an object outside it.

Given refkv's own output as a base, `check` would report `copy` at a fixed-length string dataset,
whose chunks are those of refkv's own output at the keys of a grid without its trailing axis of
bytes."""

import base64
import posixpath
import struct
from collections.abc import Callable, Mapping
from pathlib import Path, PurePosixPath
from typing import Any
from urllib.parse import quote

from refkv.errors import BudgetExceeded, Rejected
from refkv.formats.hdf5.routines import Hdf5Hierarchy, hdf5_attributes, hdf5_hierarchy
from refkv.layouts import dump
from refkv.layouts.virtualizarr._common import _fill_value_coded, _node_name, _nonfinite, _without_byte_axis
from refkv.pipeline.convention import filled
from refkv.pipeline.read import Parsed
from refkv.pipeline.values import Written
from refkv.profiles import SOURCE_NODE
from refkv.uri import file_uri, is_url
from refkv.uri import resolve as resolve_uri

# the attributes HDFParser hides (virtualizarr/parsers/hdf/hdf.py, _extract_attrs)
HIDDEN = frozenset(["REFERENCE_LIST", "CLASS", "DIMENSION_LIST", "NAME", "_Netcdf4Dimid", "_Netcdf4Coordinates",
                    "_nc3_strict", "_NCProperties"])
VLEN_UTF8: dict[str, object] = {"name": "vlen-utf8", "configuration": {}}  # as zarr-python writes the codec
NUMERIC = frozenset(["integer", "float", "enum", "bitfield"])  # HDF5 datatype classes FillValueCoder encodes
LINKS = "_LINKS"  # the HDF5 convention's record of a group's links, which the layout presents as nodes
HOPS = 16  # the soft links HDF5 follows in one path at most (H5Pset_nlinks's default)
FLOOR = 1 << 23
"""The units of work the budget `hdf5.layout_work` counts times of where the input's own nodes and
links spend less (`_Budget`): so that a small input's links may present it many times over."""
STEP = 32  # the cost of a step of the walk (but a step to a group above: 1) or of a link's resolution, and of an
# entry beyond its key and value
REFERENCE = 64  # the cost of an entry's value that is not bytes (a reference to the source's)

OPTIONS = {"links_and_references": False}
"""The layout's options for an HDF5 input, as `HDFParser` names them, and their defaults."""

# the conventions HDFParser(links_and_references=True) registers (virtualizarr/parsers/hdf/hdf.py)
LINKS_REFERENCES: dict[str, str] = {
    "uuid": "93624424-4c95-4eda-b86a-f1880206739f",
    "spec_url": "https://github.com/catalystneuro/zarr-links-references/blob/main/README.md",
    "name": "links_references",
    "description": "Links and object references between nodes of Zarr hierarchies",
}
REF: dict[str, str] = {
    "uuid": "d89b30cf-ed8c-43d5-9a16-b492f0cd8786",
    "schema_url": "https://raw.githubusercontent.com/R-CF/zarr_convention_ref/refs/tags/v2.0.0/schema.json",
    "spec_url": "https://github.com/R-CF/zarr_convention_ref/blob/v2.0.0/README.md",
    "name": "ref",
    "description": "External Reference Convention",
}
# the HDF5 convention's marks of references, §2.1
# <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#21-declaration-and-attributes>
DTYPE, REFERENCE_FIELDS = "_DTYPE", "_REFERENCE_FIELDS"
EXTERNAL = 64  # an external link's type
SIZES = {"bool": 1, "int8": 1, "uint8": 1, "int16": 2, "uint16": 2, "int32": 4, "uint32": 4, "int64": 8,
         "uint64": 8, "float16": 2, "float32": 4, "float64": 8, "complex64": 8, "complex128": 16}
"""The bytes of a compound's fixed-size member, by its data type."""


def _one(value: object, kind: object) -> object:
    """An array of one element in all as that element, as HDFParser takes `v.flatten()[0]`, but
    an array of fixed-length strings (datatype class `kind` `string`), which HDFParser keeps a
    list."""
    if kind == "string":
        return value
    inner = value
    while isinstance(inner, list) and len(inner) == 1:
        inner = inner[0]
    return value if isinstance(inner, list) else inner


def _presented(pr: Hdf5Hierarchy, path: str, kind: str | None, linked: bool = False) -> dict[str, Any]:
    """The attributes HDFParser presents for the node at `path`, `kind` its dataset's datatype
    class (None for a group), as Python values (NaN and the infinities as floats); `linked` the
    option `links_and_references`, under which an object reference is a ref convention object and
    the HDF5 convention's marks of references are left out."""
    metadata = pr.source_metadata(path) or {}
    described = metadata.get("attributes", {}) if isinstance(metadata, dict) else {}
    out: dict[str, Any] = {}
    for name, given in hdf5_attributes(pr, path).items():
        if name in HIDDEN or (kind is None and name == LINKS):
            continue
        if linked and name not in described and name in (DTYPE, REFERENCE_FIELDS):
            continue
        if linked and (described.get(name) or {}).get("class") == "reference":
            out[name] = _ref(given, path)
            if out[name] != []:  # HDFParser registers the convention for a reference or a non-empty array
                _conventions(out, REF)
            continue
        value = _one(given, (described.get(name) or {}).get("class"))
        if value is None and (described.get(name) or {}).get("class") is not None:
            value = ""  # a null dataspace: h5py's Empty, which HDFParser writes as ""
        if value == "DIMENSION_SCALE":
            continue
        out[name] = _fill_value_coded(value, kind) if name == "_FillValue" and kind in NUMERIC else value
    return out


def _string_length(pr: Hdf5Hierarchy, path: str, doc: Mapping[str, Any]) -> int | None:
    """The length of a fixed-length string dataset the HDF5 convention holds as uint8 with a
    trailing axis of its bytes, or None for another array."""
    metadata = pr.source_metadata(path)
    datatype = metadata.get("datatype") if isinstance(metadata, dict) else None
    if not isinstance(datatype, dict) or datatype.get("class") != "string" or doc.get("data_type") != "uint8":
        return None
    size, shape = datatype.get("size"), doc.get("shape") or []
    chunks = doc["chunk_grid"]["configuration"]["chunk_shape"]
    if type(size) is not int or not shape or shape[-1] != size or chunks[-1] != size:
        return None
    return size


def _bytes_fill(fill: object, length: int) -> str:
    """A uint8 fill value as a `null_terminated_bytes` one: the Base64 of `length` such bytes,
    trailing NULs dropped, as numpy holds `S<n>` (b"" for zero)."""
    byte = fill if isinstance(fill, int) and 0 <= fill < 256 else 0
    return base64.standard_b64encode(bytes([byte] * length).rstrip(b"\0")).decode()


def _relative(path: str, start: str) -> str:
    """The path from the node at `start` (its path from the root, empty for the root) to the
    absolute path `path`, as `HDFParser` writes it (`_relative_path`)."""
    return str(PurePosixPath(path).relative_to(f"/{start}", walk_up=True))


def _conventions(attrs: dict[str, Any], *conventions: Mapping[str, str]) -> None:
    """Each convention in `attrs`' `zarr_conventions`, once, as `HDFParser` registers them
    (`_add_conventions`)."""
    registered = list(attrs.get("zarr_conventions", []))
    uuids = {entry.get("uuid") for entry in registered if isinstance(entry, dict)}
    attrs["zarr_conventions"] = registered + [dict(c) for c in conventions if c["uuid"] not in uuids]


def _ref(value: object, path: str) -> object:
    """An attribute of object references (the HDF5 convention's `_REFERENCE`, §5
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#5-object-references>) of the node at
    `path` as ref convention objects, relative to the node: None for a null reference, or one to no
    object the convention walks (`_ref_object`)."""
    if isinstance(value, list):
        return [_ref(v, path) for v in value]
    reference = value.get("_REFERENCE") if isinstance(value, dict) else None
    target = reference.get("path") if isinstance(reference, dict) else None
    return {"ref": {"node": _relative(target, path)}} if isinstance(target, str) and target else None


def _external(base: str, filename: str) -> str:
    """Where an external link's file is, as `HDFParser` resolves it against the URL it is given
    (`_resolve_external`): an absolute name, normalized and percent-encoded, as a `file:` URL (even
    one that holds `://`, which `HDFParser` keeps as it is); else a name with `://` as it is; else
    the name, percent-encoded, beside the input at `base` (`Hdf5Hierarchy.url`: a URL, or a local
    file's path percent-encoded, relative to the working directory or not), resolved as RFC 3986
    resolves a reference (`refkv.uri.resolve`), its dot segments removed."""
    if filename.startswith("/"):  # an absolute path, `//` and all, as POSIX reads it: no host
        return resolve_uri("file:///", quote(posixpath.normpath("/" + filename.lstrip("/")), safe="/"))
    if "://" in filename:
        return filename
    if not is_url(base):
        base = resolve_uri(file_uri(Path.cwd()).rstrip("/") + "/", base)
    return resolve_uri(base, quote(filename, safe="/"))


def _group_links(pr: Hdf5Hierarchy, path: str, links: Mapping[str, str]) -> dict[str, Any]:
    """The links of the group at `path` as `HDFParser(links_and_references=True)` records them, by
    name (`_link_target`): `links`, the group's soft and hard links, and its external links."""
    out: dict[str, dict[str, Any]] = {}
    for name, target in links.items():
        out[name] = {"ref": {"node": _relative(target, path) if target.startswith("/") else target}}
    metadata = pr.source_metadata(path)
    for link in (metadata.get("external_links") if isinstance(metadata, dict) else None) or []:
        if (isinstance(link, dict) and link.get("type") == EXTERNAL and isinstance(link.get("name"), str)
                and isinstance(link.get("file"), str) and isinstance(link.get("path"), str)):
            out[link["name"]] = {"ref": {"uri": _external(pr.url, link["file"]),
                                         "node": "/" + link["path"].lstrip("/")}}
    return dict(sorted(out.items(), key=lambda item: item[0].encode()))


def _vlen(data: bytes) -> list[str]:
    """The strings of a `vlen-utf8` chunk."""
    (count,), at = struct.unpack_from("<I", data), 4
    out: list[str] = []
    for _ in range(count):
        (length,) = struct.unpack_from("<I", data, at)
        out.append(data[at + 4:at + 4 + length].decode())
        at += 4 + length
    return out


def _vlen_bytes(strings: list[str]) -> bytes:
    """`strings` as a `vlen-utf8` chunk."""
    encoded = [s.encode() for s in strings]
    return struct.pack("<I", len(encoded)) + b"".join(struct.pack("<I", len(e)) + e for e in encoded)


def _chunk_bytes(value: object, path: str) -> bytes:
    """A chunk the HDF5 convention writes as a bytes entry (§3.3
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#33-compounds>, §5
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#5-object-references>), as bytes."""
    data = filled(value)  # pyrefly: ignore[bad-argument-type]
    if not isinstance(data, bytes):
        raise Rejected(f"{path}: a chunk of object references that is not a bytes entry")
    return data


def _field_size(data_type: object, path: str) -> int:
    """The bytes of a compound member of `data_type`."""
    if isinstance(data_type, str) and data_type in SIZES:
        return SIZES[data_type]
    if isinstance(data_type, dict) and data_type.get("name") == "fixed_length_utf32":
        return int(data_type["configuration"]["length_bytes"])
    raise Rejected(f"{path}: a compound of object references with a member of data type {data_type!r}, "
                   "which the option links_and_references does not repack")


def _references(chunks: Mapping[str, Any], path: str) -> dict[str, Any]:
    """A dataset of object references' chunks with its targets' paths relative to it, as
    `HDFParser(links_and_references=True)` presents it (`_reference_paths`)."""
    return {k: _vlen_bytes([_relative(s, path) if s else "" for s in _vlen(_chunk_bytes(v, path))])
            for k, v in chunks.items()}


def _records(doc: dict[str, Any], chunks: Mapping[str, Any], path: str,
             fields: list[str]) -> tuple[dict[str, Any], dict[str, Any]]:
    """A compound's data type and chunks with its reference members `fields` repacked as its
    targets' paths relative to it, each member as wide as its longest path, at least one code
    point, as `HDFParser(links_and_references=True)` presents it (`_read_compound`)."""
    members = list(doc["data_type"]["configuration"]["fields"])
    sizes = [_field_size(m["data_type"], path) for m in members]
    record = sum(sizes)
    rows: dict[str, list[list[bytes | str]]] = {}
    for key, value in chunks.items():
        data = _chunk_bytes(value, path)
        rows[key] = []
        for start in range(0, len(data) - len(data) % record, record) if record else ():
            row: list[bytes | str] = []
            at = start
            for member, size in zip(members, sizes, strict=True):
                part = data[at:at + size]
                if member["name"] in fields:
                    target = part.decode("utf-32-le").rstrip("\0")
                    row.append(_relative(target, path) if target else "")
                else:
                    row.append(part)
                at += size
            rows[key].append(row)
    widths = {i: max([len(r[i]) for rs in rows.values() for r in rs] + [1])
              for i, m in enumerate(members) if m["name"] in fields}
    for i, width in widths.items():
        members[i] = {**members[i], "data_type": {"name": "fixed_length_utf32",
                                                  "configuration": {"length_bytes": 4 * width}}}
    data_type = {**doc["data_type"], "configuration": {**doc["data_type"]["configuration"], "fields": members}}
    return data_type, {key: b"".join(cell.ljust(widths[i], "\0").encode("utf-32-le") if isinstance(cell, str)
                                     else cell for r in rs for i, cell in enumerate(r))
                       for key, rs in rows.items()}


def _size(value: object) -> int:
    """The cost of an entry's value: its bytes, or `REFERENCE`."""
    return len(value) if isinstance(value, (bytes, bytearray, memoryview)) else REFERENCE


class _Budget:
    """What the layout may spend presenting an input: `copies` (the budget `hdf5.layout_work`) times
    what the walk of the nodes the HDF5 convention presents spends, links not followed, and what
    parsing its links' paths does, or times `FLOOR` where that is more (`own` None for no limit:
    `spent` then counts). Each step of the walk and of a link's resolution, and each entry written,
    is spent before it is taken."""

    def __init__(self, own: int | None, copies: int = 0) -> None:
        self.copies = copies
        self.left = None if own is None else copies * max(own, FLOOR)
        self.spent = 0

    def spend(self, cost: int) -> None:
        self.spent += cost
        if self.left is None:
            return
        self.left -= cost
        if self.left < 0:
            raise BudgetExceeded(f"budget: an HDF5 file whose presentation, its links followed, takes more than "
                                 f"{self.copies} times the work of presenting its own nodes and parsing its links' "
                                 f'paths, or of {FLOOR} units where that is more (limit "hdf5.layout_work")',
                                 limit="hdf5.layout_work", format="hdf5")


def _links(pr: Hdf5Hierarchy) -> dict[str, dict[str, str]]:
    """Each group's links, by its path: each link's path, by its name, a name the convention
    records for two links (as it records a name that is not UTF-8 by its ISO 8859-1 reading) left
    out."""
    out: dict[str, dict[str, str]] = {}
    for path in pr.nodes():
        if pr.node_type(path) != "group":
            continue
        named: dict[str, str] = {}
        twice: set[str] = set()
        for link in pr.attributes(path).get(LINKS) or []:
            if isinstance(link, dict) and isinstance(link.get("name"), str) and isinstance(link.get("path"), str):
                twice.update([link["name"]] if link["name"] in named else [])
                named[link["name"]] = link["path"]
        out[path] = {name: target for name, target in named.items() if name not in twice}
    return out


class _Resolver:
    """Where HDF5 reaches a node by a soft link's path, as the HDF5 convention presents nodes
    (`children`, each group's by name) and records links (`links`), following at most `HOPS` links
    in one path, each step spent from `budget`."""

    def __init__(self, children: Mapping[str, Mapping[str, str]], links: Mapping[str, Mapping[str, str]],
                 budget: _Budget) -> None:
        self.children, self.links, self.budget = children, links, budget
        self.parts: dict[tuple[str, str], tuple[bool, list[str]]] = {}

    def link(self, group: str, name: str) -> str | None:
        """The path the HDF5 convention presents the target of the link `name` of `group` at, or
        None for a link that reaches no node within `HOPS` links."""
        return self._follow(group, name, [HOPS])

    def _split(self, group: str, name: str) -> tuple[bool, list[str]]:
        """Whether the link's path is absolute, and its names but `.` and empty ones: once."""
        key = (group, name)
        if key not in self.parts:
            path = self.links[group][name]
            self.budget.spend(STEP + len(path))
            self.parts[key] = (path.startswith("/"), [n for n in path.split("/") if n not in ("", ".")])
        return self.parts[key]

    def _follow(self, group: str, name: str, hops: list[int]) -> str | None:
        hops[0] -= 1
        if hops[0] < 0:
            return None
        absolute, names = self._split(group, name)
        at = "" if absolute else group
        for part in names:
            self.budget.spend(STEP)
            child = self.children.get(at, {}).get(part)
            if child is not None:
                at = child
                continue
            if part not in self.links.get(at, {}):
                return None
            target = self._follow(at, part, hops)
            if target is None:
                return None
            at = target
        return at


def _above(group: str, parent: Mapping[str, str], budget: _Budget) -> list[str]:
    """The group at `group` and each group that holds it, up to the root, each spent from
    `budget` as one. In the walk of the file's own nodes that is no more than its key's `/`s, so
    that a file of deep groups does not raise the budget past what its keys and values are."""
    out = [group]
    while out[-1]:
        budget.spend(1)
        out.append(parent[out[-1]])
    return out


SCALE_CLASS = "DIMENSION_SCALE"
Axis = str | int | None
"""How `HDFParser` names an axis (`_axes`): a dimension scale's path, `""` for the dataset's own,
`phony_dim_<n>` by its place `n`, or None for the HDF5 convention's name."""


def _scale(o: Mapping[str, Any]) -> bool | None:
    """Whether h5py takes the dataset the description's object `o` describes for a dimension scale
    (`h5py.h5ds.is_scale`, HDF5's `H5DSis_scale`), as `HDFParser` asks: its `CLASS` attribute a
    fixed-length null-terminated string of 16 bytes, of any character set and dataspace, whose first
    element's text, to its first NUL, and `DIMENSION_SCALE` agree as far as the shorter goes (so an
    empty one too). None where the description does not tell: a shared datatype, or one that does
    not read."""
    attributes = o.get("attributes")
    found = [a for a in attributes if isinstance(a, dict) and a.get("name") == "CLASS"] if isinstance(attributes,
                                                                                                    list) else []
    if not found:
        return False
    datatype = found[0].get("datatype")
    if not isinstance(datatype, dict):
        return None
    if (datatype.get("class"), datatype.get("padding"), datatype.get("size")) != ("string", "nullterm", 16):
        return False
    text = o["dimension_scale"].get("CLASS") if isinstance(o.get("dimension_scale"), dict) else None
    if not isinstance(text, str):
        return None
    shorter = min(len(text), len(SCALE_CLASS))
    return text[:shorter] == SCALE_CLASS[:shorter]


def _axes(description: Mapping[str, Any]) -> dict[str, list[Axis]]:
    """How `HDFParser` names each axis of each dataset (`_dataset_dims`), by the dataset's path, from
    the parser's description (formats/hdf5/spec.md §8.7
    <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#87-the-description>; a store's,
    its named file's): the path from `/` of the one dimension scale its `DIMENSION_LIST` attaches to
    the axis; `""` for an axis of a dataset that is itself a dimension scale (`_scale`); the axis's
    place, for `phony_dim_<n>`, where the list attaches none; None where the HDF5 convention's name
    is kept: an axis the list attaches more than one scale to of a dataset that is not a scale (on
    which `HDFParser` fails), whose
    scales do not read, of a list that is not one entry an axis, or whose scale no path of valid
    UTF-8 reaches, and one `_scale` cannot tell of. A dataset whose own path is not valid UTF-8 has
    none."""
    if isinstance(files := description.get("files"), dict):
        description = files.get(description.get("named_key"), {})
    objects = description.get("objects")
    if not isinstance(objects, list):
        return {}
    paths = {o["address"]: "/" + "/".join(o["segments"]) for o in objects
             if isinstance(o.get("segments"), list) and all(isinstance(s, str) for s in o["segments"])}
    out: dict[str, list[Axis]] = {}
    for o in objects:
        dims = o.get("dims")
        if o.get("kind") != "dataset" or not isinstance(dims, list) or o.get("address") not in paths:
            continue
        listed = o.get("dimension_list")
        scales = listed.get("scales") if isinstance(listed, dict) else None
        own = _scale(o)
        axes: list[Axis] = []
        for n in range(len(dims)):
            if listed is None:
                attached: list[int] = []
            elif isinstance(scales, list) and len(scales) == len(dims) and isinstance(scales[n], list):
                attached = scales[n]
            else:
                axes.append(None)
                continue
            if len(attached) == 1:  # in `_dataset_dims`'s order: one scale, a scale itself, more, none
                axes.append(paths.get(attached[0]))
            elif own:
                axes.append("")
            else:
                axes.append(None if attached or own is None else n)
        out[paths[o["address"]][1:]] = axes
    return out


def _names(axes: list[Axis], at: str, given: list[str | None] | None) -> list[str | None]:
    """The dimension names `HDFParser` gives an array whose axes `_axes` gives, presented at `at`:
    a path taken from `/`, with the path of the group it is presented in removed from its start as
    text, then a `/` (`_dataset_dims`'s `removeprefix`); the HDF5 convention's (`given`) for None."""
    group = "/" + at.rpartition("/")[0]
    kept = given if given is not None and len(given) == len(axes) else [None] * len(axes)
    out: list[str | None] = []
    for axis, name in zip(axes, kept, strict=True):
        if axis is None:
            out.append(name)
        elif isinstance(axis, int):
            out.append(f"phony_dim_{axis}")
        else:
            out.append((axis or f"/{at}").removeprefix(group).removeprefix("/"))
    return out


def _hdf5(pr: Hdf5Hierarchy, token: bool, axes: Mapping[str, list[Axis]], copies: int, depth: int) -> Written:
    """An HDF5 input as `HDFParser` presents it, from the HDF5 convention's hierarchy, an edge
    chunk the convention copies written as bytes: each node at its own path and at each path its
    links reach it by, walked depth first (`virtualizarr/parsers/hdf/hdf.py`,
    `_construct_manifest_group`). `BudgetExceeded` deeper than `depth` groups (the budget
    `hdf5.layout_depth`) and than the file's own nodes, or past the `_Budget` of `copies`
    (`hdf5.layout_work`) times what the walk of the nodes alone spends: so a file with no links is
    not, at one time or more."""
    nodes = pr.nodes()
    docs: dict[str, tuple[dict[str, Any], list[str | None] | None]] = {}
    entries = {path: _node(pr, path, token, axes=axes.get(path), docs=docs) for path in nodes}
    links = _links(pr)
    parent: dict[str, str] = {}
    children: dict[str, dict[str, str]] = {path: {} for path in links}  # each group's, by name: its path
    for path in nodes:
        if path:
            above, _, name = path.rpartition("/")
            parent[path] = above
            children[above][name] = path
    deepest = max([depth, *(path.count("/") + 1 for path in nodes if path)])
    alone = _Budget(None)
    _walk(entries, children, parent, deepest, depth, alone, None)
    budget = _Budget(alone.spent + sum(STEP + len(target) for named in links.values() for target in named.values()),
                     copies)
    members = {group: dict(named) for group, named in children.items()}
    resolver = _Resolver(children, links, budget)
    for group, named in links.items():
        for name in named:
            if name not in members[group] and _node_name(name) and (group or name != SOURCE_NODE):
                target = resolver.link(group, name)
                if target is not None:
                    members[group][name] = target

    def again(node: str, at: str) -> bytes | None:
        """The document of the array `node` presented at `at`, where its names differ there."""
        if node not in docs or at == node:
            return None
        doc, given = docs[node]
        names = _names(axes[node], at, given)
        return None if names == doc.get("dimension_names") else dump({**doc, "dimension_names": names},
                                                                       allow_nan=token)

    out = Written()
    _walk(entries, members, parent, deepest, depth, budget, out, again)
    return out


def _walk(entries: Mapping[str, Written], members: Mapping[str, Mapping[str, str]], parent: Mapping[str, str],
          deepest: int, limit: int, budget: _Budget, out: Written | None,
          again: Callable[[str, str], bytes | None] | None = None) -> None:
    """Each node's `entries` into `out` (None to spend alone) at each path the walk of each
    group's `members` from the root reaches it by, depth first, a member that holds (or is) a
    group the walk is in not followed, its `zarr.json` the one `again` gives for it at that path
    where it gives one; each step spent from `budget`. `BudgetExceeded` for a node deeper than
    `deepest` groups: the budget `hdf5.layout_depth`'s value `limit`, or the file's own nodes'
    depth where they are deeper. The message states the limit, and the nodes' depth where it is
    the one passed: a limit raised below it refuses the input again."""
    held: dict[str, int] = {}  # each group that holds (or is) a group the walk is in, how many times
    # ("enter", node, its key's prefix, depth) and ("leave", group); a prefix is made on entering
    stack: list[tuple[str, str, str, int]] = [("enter", "", "", 0)]
    while stack:
        action, node, prefix, depth = stack.pop()
        if action == "leave":
            for g in _above(node, parent, budget):
                held[g] -= 1
            continue
        group = node in members
        if group and held.get(node):
            continue  # it holds a group the walk is in: it would present that group again below itself
        if depth > deepest:
            own = f", and deeper than the file's own nodes, {deepest} groups deep" if deepest > limit else ""
            raise BudgetExceeded(f"budget: a link that presents an HDF5 node more than {limit} groups deep{own} "
                                 '(limit "hdf5.layout_depth")', limit="hdf5.layout_depth", format="hdf5")
        for k, v in entries[node].items():
            if k == "zarr.json" and again is not None and (redone := again(node, prefix[:-1])) is not None:
                v = redone  # noqa: PLW2901
            budget.spend(len(prefix) + len(k) + _size(v) + STEP)
            if out is not None:
                out[f"{prefix}{k}"] = v
        if not group:
            continue
        for g in _above(node, parent, budget):
            held[g] = held.get(g, 0) + 1
        stack.append(("leave", node, "", depth))
        for name, target in members[node].items():
            budget.spend(STEP + len(prefix) + len(name) + 1)
            stack.append(("enter", target, f"{prefix}{name}/", depth + 1))


def _node(pr: Hdf5Hierarchy, path: str, token: bool, links: Mapping[str, str] | None = None, *,
          axes: list[Axis] | None = None,
          docs: dict[str, tuple[dict[str, Any], list[str | None] | None]] | None = None) -> Written:
    """The entries of the node at `path` as HDFParser presents it, by key relative to the node, an
    array's `axes` named as `_names` names them there; with a group's `links` (each one's path, by
    name; for every node of an input, a group's or not, an empty one too), as
    `HDFParser(links_and_references=True)` presents it. An array whose names depend on the group it
    is presented in has its document, and the HDF5 convention's names, put in `docs`."""
    out = Written()
    linked = links is not None
    if pr.node_type(path) == "group":
        attrs = _presented(pr, path, None, linked)
        if links is not None and (recorded := _group_links(pr, path, links)):
            _conventions(attrs, LINKS_REFERENCES, REF)
            attrs["links_references"] = {"links": recorded}
        attrs = _nonfinite(attrs, token)
        out["zarr.json"] = dump({"zarr_format": 3, "node_type": "group", "attributes": attrs}, allow_nan=token)
        return out
    doc, chunks = pr.array_entries(path)
    metadata = pr.source_metadata(path) or {}
    datatype = metadata.get("datatype") if isinstance(metadata, dict) else None
    kind = datatype.get("class") if isinstance(datatype, dict) else None
    doc = dict(doc)
    length = _string_length(pr, path, doc)
    if length is not None:
        doc, chunks = _without_byte_axis(doc, chunks, "null_terminated_bytes", length,
                                         _bytes_fill(doc.get("fill_value"), length))
        kind = "string"
    if doc.get("dimension_names") is None and doc["shape"] == []:
        doc["dimension_names"] = list[str]()
    if axes is not None:
        given = doc.get("dimension_names")
        names = _names(axes, path, given)
        if any(n is not None for n in names):
            doc["dimension_names"] = names
        if docs is not None and any(isinstance(a, str) for a in axes):
            docs[path] = (doc, given)
    doc["codecs"] = [VLEN_UTF8 if c == {"name": "vlen-utf8"} else c for c in doc["codecs"]]
    attrs = _presented(pr, path, kind, linked)
    marks = pr.attributes(path)
    if linked and marks.get(DTYPE) == "object_reference" and doc.get("data_type") == "string":
        chunks = _references(chunks, path)
        _conventions(attrs, LINKS_REFERENCES)
        attrs["links_references"] = {"references": True}
    elif linked and isinstance(fields := marks.get(REFERENCE_FIELDS), list) and fields:
        doc["data_type"], chunks = _records(doc, chunks, path, [str(f) for f in fields])
        # HDFParser adds the convention to the list as it is, without looking whether it is there
        attrs["zarr_conventions"] = [*attrs.get("zarr_conventions", []), dict(LINKS_REFERENCES)]
        attrs["links_references"] = {"references": [str(f) for f in fields]}
    doc["attributes"] = _nonfinite(attrs, token)
    out["zarr.json"] = dump(doc, allow_nan=token)
    out.update({k: filled(v) for k, v in chunks.items()})
    return out


def _linked(pr: Hdf5Hierarchy, token: bool, axes: Mapping[str, list[Axis]]) -> Written:
    """An HDF5 input as `HDFParser(links_and_references=True)` presents it: each node the HDF5
    convention presents at its own path alone, but one an external link presents and what is below
    it, its links recorded in its group's attributes."""
    links = _links(pr)
    out = Written()
    external: set[str] = set()
    for path in pr.nodes():
        metadata = pr.source_metadata(path)
        if (path and path.rpartition("/")[0] in external) or (isinstance(metadata, dict) and "external" in metadata):
            external.add(path)
            continue
        prefix = f"{path}/" if path else ""
        for k, v in _node(pr, path, token, links.get(path, {}), axes=axes.get(path)).items():
            out[f"{prefix}{k}"] = v
    return out


def write(parsed: Parsed, token: bool, links_and_references: bool = False) -> Written:
    """An HDF5 or netCDF-4 input as `HDFParser` presents it; `token` whether a NaN or infinite attribute
    is a bare JSON token (the option `nonfinite`), and `links_and_references` the option of that name
    (`OPTIONS`)."""
    pr = hdf5_hierarchy(parsed)
    axes = _axes(parsed.description)
    if links_and_references:
        return _linked(pr, token, axes)
    return _hdf5(pr, token, axes, parsed.ir.limit("hdf5.layout_work"), parsed.ir.limit("hdf5.layout_depth"))

