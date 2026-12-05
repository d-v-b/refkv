"""How the layout `refkv.experimental-virtualizarr` presents an HDF5 or netCDF-4 input, as VirtualiZarr 2.8.0's
`HDFParser` does (`virtualizarr/parsers/hdf/hdf.py`).

**HDF5 and netCDF-4** (`HDFParser`): every group and dataset the HDF5 convention presents at its
path (`refkv.build.hdf5_hierarchy`, made from the parser's description: no output of refkv's),
and again at each other path HDF5 reaches it by, as `HDFParser` follows every link: a group's
soft links and its hard links to an object presented elsewhere (the HDF5 convention's `_LINKS`,
formats/hdf5/spec.md §2.3 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#23-links>,
which the layout does not write) each present their target there, a group with everything below
it. Each node has its `dimension_names` (its dimension scales, else the names netCDF-4 gives an axis without
one), and `[]` for a scalar. Attributes are the source's, as `coding.hdf5_attributes` gives them,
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
- a node a link presents has its target's dimension names, where `HDFParser` names a copy's
  dimension scales by their path from the copy's group;
- an input whose links would present or walk more than `COPIES` times what its own nodes and links
  do (keys, values and steps, `_Budget`), and more than `FLOOR`, is `Rejected`, as is one whose
  links would present a node deeper than `DEPTH` groups (and than its own nodes): `HDFParser`
  presents every copy, however many;

- the names netCDF-4 gives an axis without a dimension scale (a dimension scale of its group of
  the same size, else `phony_dim_<n>`, numbered across the file by size), where `HDFParser` names
  every such axis `phony_dim_<axis>`, which gives one name two sizes in a group that xarray then
  refuses to open;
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

Given refkv's own output as a base, `check` would report `copy` at a fixed-length string dataset,
whose chunks are those of refkv's own output at the keys of a grid without its trailing axis of
bytes."""

import base64
from collections.abc import Mapping
from typing import Any

from refkv.errors import Rejected
from refkv.formats.hdf5.routines import Hdf5Hierarchy, hdf5_attributes, hdf5_hierarchy
from refkv.layouts import dump
from refkv.layouts.virtualizarr._common import _fill_value_coded, _node_name, _nonfinite, _without_byte_axis
from refkv.pipeline.convention import filled
from refkv.pipeline.read import Parsed
from refkv.pipeline.values import Written
from refkv.profiles import SOURCE_NODE

# the attributes HDFParser hides (virtualizarr/parsers/hdf/hdf.py, _extract_attrs)
HIDDEN = frozenset(["REFERENCE_LIST", "CLASS", "DIMENSION_LIST", "NAME", "_Netcdf4Dimid", "_Netcdf4Coordinates",
                    "_nc3_strict", "_NCProperties"])
VLEN_UTF8: dict[str, object] = {"name": "vlen-utf8", "configuration": {}}  # as zarr-python writes the codec
NUMERIC = frozenset(["integer", "float", "enum", "bitfield"])  # HDF5 datatype classes FillValueCoder encodes
LINKS = "_LINKS"  # the HDF5 convention's record of a group's links, which the layout presents as nodes
HOPS = 16  # the soft links HDF5 follows in one path at most (H5Pset_nlinks's default)
DEPTH = 64
"""The most groups a path the layout presents a node at may pass through, links followed, where
the file's own nodes are not deeper: deeper is `Rejected`."""
COPIES = 8
"""How many times what presenting an input's own nodes and parsing its links' paths spends
(`_Budget`) the layout spends at most, links followed, where that is more than `FLOOR`: more is `Rejected`."""
FLOOR = 1 << 26
STEP = 32  # the cost of a step of the walk (but a step to a group above: 1) or of a link's resolution, and of an
# entry beyond its key and value
REFERENCE = 64  # the cost of an entry's value that is not bytes (a reference to the source's)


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


def _presented(pr: Hdf5Hierarchy, path: str, kind: str | None) -> dict[str, Any]:
    """The attributes HDFParser presents for the node at `path`, `kind` its dataset's datatype
    class (None for a group), as Python values (NaN and the infinities as floats)."""
    metadata = pr.source_metadata(path) or {}
    described = metadata.get("attributes", {}) if isinstance(metadata, dict) else {}
    out: dict[str, Any] = {}
    for name, given in hdf5_attributes(pr, path).items():
        if name in HIDDEN or (kind is None and name == LINKS):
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


def _size(value: object) -> int:
    """The cost of an entry's value: its bytes, or `REFERENCE`."""
    return len(value) if isinstance(value, (bytes, bytearray, memoryview)) else REFERENCE


class _Budget:
    """What the layout may spend presenting an input: `COPIES` times what the walk of the nodes the
    HDF5 convention presents spends, links not followed, and what parsing its links' paths does,
    or `FLOOR` where more (None for no limit: `spent` then counts). Each step of the walk and of
    a link's resolution, and each entry written, is spent before it is taken."""

    def __init__(self, own: int | None) -> None:
        self.left = None if own is None else max(COPIES * own, FLOOR)
        self.spent = 0

    def spend(self, cost: int) -> None:
        self.spent += cost
        if self.left is None:
            return
        self.left -= cost
        if self.left < 0:
            raise Rejected(f"an HDF5 file whose presentation, its links followed, takes more than {COPIES} times "
                           "the work of presenting its own nodes and parsing its links' paths, and more than "
                           f"{FLOOR} units")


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


def _hdf5(pr: Hdf5Hierarchy, token: bool) -> Written:
    """An HDF5 input as `HDFParser` presents it, from the HDF5 convention's hierarchy, an edge
    chunk the convention copies written as bytes: each node at its own path and at each path its
    links reach it by, walked depth first (`virtualizarr/parsers/hdf/hdf.py`,
    `_construct_manifest_group`). `Rejected` deeper than `DEPTH` (or the file's own nodes) or past
    the `_Budget`, of what the walk of the nodes alone spends: so a file with no links is not."""
    nodes = pr.nodes()
    entries = {path: _node(pr, path, token) for path in nodes}
    links = _links(pr)
    parent: dict[str, str] = {}
    children: dict[str, dict[str, str]] = {path: {} for path in links}  # each group's, by name: its path
    for path in nodes:
        if path:
            above, _, name = path.rpartition("/")
            parent[path] = above
            children[above][name] = path
    deepest = max([DEPTH, *(path.count("/") + 1 for path in nodes if path)])
    alone = _Budget(None)
    _walk(entries, children, parent, deepest, alone, None)
    budget = _Budget(alone.spent + sum(STEP + len(target) for named in links.values() for target in named.values()))
    members = {group: dict(named) for group, named in children.items()}
    resolver = _Resolver(children, links, budget)
    for group, named in links.items():
        for name in named:
            if name not in members[group] and _node_name(name) and (group or name != SOURCE_NODE):
                target = resolver.link(group, name)
                if target is not None:
                    members[group][name] = target
    out = Written()
    _walk(entries, members, parent, deepest, budget, out)
    return out


def _walk(entries: Mapping[str, Written], members: Mapping[str, Mapping[str, str]], parent: Mapping[str, str],
          deepest: int, budget: _Budget, out: Written | None) -> None:
    """Each node's `entries` into `out` (None to spend alone) at each path the walk of each
    group's `members` from the root reaches it by, depth first, a member that holds (or is) a
    group the walk is in not followed; each step spent from `budget`. `Rejected` for a node
    deeper than `deepest` groups."""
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
            raise Rejected(f"a link that presents an HDF5 node more than {deepest} groups deep")
        for k, v in entries[node].items():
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


def _node(pr: Hdf5Hierarchy, path: str, token: bool) -> Written:
    """The entries of the node at `path` as HDFParser presents it, by key relative to the node."""
    out = Written()
    if pr.node_type(path) == "group":
        attrs = _nonfinite(_presented(pr, path, None), token)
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
    doc["codecs"] = [VLEN_UTF8 if c == {"name": "vlen-utf8"} else c for c in doc["codecs"]]
    doc["attributes"] = _nonfinite(_presented(pr, path, kind), token)
    out["zarr.json"] = dump(doc, allow_nan=token)
    out.update({k: filled(v) for k, v in chunks.items()})
    return out


def write(parsed: Parsed, token: bool) -> Written:
    """An HDF5 or netCDF-4 input as `HDFParser` presents it; `token` whether a NaN or infinite attribute
    is a bare JSON token (the option `nonfinite`)."""
    return _hdf5(hdf5_hierarchy(parsed), token)

