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
  whose path names nothing, or that follows more than 16 soft links (as HDF5 follows at most 16 in
  a path); and a link to a group that holds it, or that holds the group the link is reached
  through, is not followed, where `HDFParser` follows it until Python's recursion limit;
- an external link presents what the HDF5 convention presents for it (nothing for a file, and its
  target for a store, §8.6 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#86-external-files>,
  whose own links are not followed), where `HDFParser` presents its target with chunk references
  into the file it parses, not the target's;
- a link to an object the HDF5 convention does not present (one whose own path is not a node
  name, as under a group named `__g`, §2.2 <https://github.com/d-v-b/refkv/blob/main/formats/hdf5/spec.md#22-paths>)
  presents nothing, nor does a link that would take the name of a group's member, or the root's
  `refkv_source`; a link whose name is not valid UTF-8, on which `HDFParser` fails, is presented
  by the name the HDF5 convention records for it (§11's `Name`);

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
"""How many times the entries (and their keys' bytes) of the nodes the HDF5 convention presents the
layout writes and walks at most, with the nodes links present, beyond `FLOOR` and `FLOOR_BYTES`:
more is `Rejected`."""
FLOOR = 1 << 20
FLOOR_BYTES = 1 << 26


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


def _links(pr: Hdf5Hierarchy) -> dict[str, dict[str, str]]:
    """Each group's links, by its path: each link's path, by its name."""
    out: dict[str, dict[str, str]] = {}
    for path in pr.nodes():
        if pr.node_type(path) == "group":
            listed = pr.attributes(path).get(LINKS) or []
            out[path] = {link["name"]: link["path"] for link in listed
                         if isinstance(link, dict) and isinstance(link.get("name"), str)
                         and isinstance(link.get("path"), str)}
    return out


class _Resolver:
    """Where HDF5 reaches a node by a soft link's path, as the HDF5 convention presents nodes and
    records links (`_LINKS`), following at most `HOPS` links in one path."""

    def __init__(self, pr: Hdf5Hierarchy, links: Mapping[str, Mapping[str, str]]) -> None:
        self.pr, self.links = pr, links

    def link(self, group: str, name: str) -> str | None:
        """The path the HDF5 convention presents the target of the link `name` of `group` at, or
        None for a link that reaches no node within `HOPS` links."""
        return self._path(group, self.links[group][name], [HOPS - 1])

    def _path(self, group: str, path: str, hops: list[int]) -> str | None:
        """The node HDF5 reaches by `path` from `group`, against the root if absolute, else against
        the group, each link along the way followed while `hops` (shared by the whole path) lasts.
        A second hard link is followed as a soft link is, and counted, as the convention records
        both alike."""
        at = "" if path.startswith("/") else group
        for name in path.split("/"):
            if name in ("", "."):
                continue
            child = f"{at}/{name}" if at else name
            if self.pr.node_type(child) is not None:
                at = child
                continue
            link = self.links.get(at, {}).get(name)
            hops[0] -= 1
            if link is None or hops[0] < 0:
                return None
            target = self._path(at, link, hops)
            if target is None:
                return None
            at = target
        return at


class _Budget:
    """What the layout may write and walk of an input: `COPIES` times its own nodes' entries and
    their keys' bytes, or `FLOOR` and `FLOOR_BYTES` where more."""

    def __init__(self, entries: Mapping[str, Written]) -> None:
        own = [(len(e), sum(map(len, e))) for e in entries.values()]
        self.entries = max(COPIES * sum(n for n, _ in own), FLOOR)
        self.bytes = max(COPIES * sum(b for _, b in own), FLOOR_BYTES)

    def spend(self, entries: int, key_bytes: int) -> None:
        self.entries -= entries
        self.bytes -= key_bytes
        if self.entries < 0 or self.bytes < 0:
            raise Rejected(f"refkv.virtualizarr presents and walks at most {COPIES} times the entries of an HDF5 "
                           "file's own nodes, and the bytes of their keys, which its links exceed")


def _members(pr: Hdf5Hierarchy) -> dict[str, dict[str, str]]:
    """Each group's members as HDFParser walks them (`virtualizarr/parsers/hdf/hdf.py`,
    `_construct_manifest_group`), by the group's path: the path the HDF5 convention presents each
    at, by its name, its children first, then each link that reaches a node and takes no name
    taken (nor the root's `refkv_source`)."""
    links = _links(pr)
    resolver = _Resolver(pr, links)
    members: dict[str, dict[str, str]] = {path: {} for path in links}
    for path in pr.nodes():
        if path:
            parent, _, name = path.rpartition("/")
            members[parent][name] = path
    for group, named in links.items():
        for name in named:
            if name in members[group] or not _node_name(name) or (not group and name == SOURCE_NODE):
                continue
            target = resolver.link(group, name)
            if target is not None:
                members[group][name] = target
    return members


def _hdf5(pr: Hdf5Hierarchy, token: bool) -> Written:
    """An HDF5 input as `HDFParser` presents it, from the HDF5 convention's hierarchy, an edge
    chunk the convention copies written as bytes: each node at its own path and at each path its
    links reach it by, walked depth first, a link to a group the walk is in not followed.
    `Rejected` deeper than `DEPTH` (or the file's own nodes) or past the `_Budget`."""
    entries = {path: _node(pr, path, token) for path in pr.nodes()}
    budget = _Budget(entries)
    members = _members(pr)
    deepest = max([DEPTH, *(path.count("/") + 1 for path in entries if path)])
    out = Written()
    stack: list[tuple[str, str, frozenset[str], int]] = [("", "", frozenset({""}), 0)]
    while stack:
        at, node, within, depth = stack.pop()
        prefix = f"{at}/" if at else ""
        for k, v in entries[node].items():
            budget.spend(1, len(prefix) + len(k))
            out[f"{prefix}{k}"] = v
        for name, target in members.get(node, {}).items():
            budget.spend(1, 0)
            if target in within:
                continue
            if depth >= deepest:
                raise Rejected(f"refkv.virtualizarr presents an HDF5 node at most {deepest} groups deep, which a "
                               "link exceeds")
            group = pr.node_type(target) == "group"
            stack.append((f"{prefix}{name}", target, within | {target} if group else within, depth + 1))
    return out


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

