"""A zarrifier's output (`Output`), which becomes a `refkv.ReferenceStore` (`to_store`) that
`save_vzip` or `save_phkv` writes, and an output the Rust core built as one (`from_rust`): a file
run's (`refkv._core.Run.project`) or a store run's (`refkv._core.StoreRun.project`;
rust/refkv-core/src/run/store.rs, design/IR.md §4
<https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>). A store run's output
references the store's objects through one url source per object some reference uses, its size
pinned, in order of first use, and its data sources follow (spec/zarrify.md §1.4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>)."""

from __future__ import annotations

import os
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import TYPE_CHECKING, Literal

from refkv import _json
from refkv._rules import PAGE_SIZE, late
from refkv.host.urls import object_urls
from refkv.pb import Concat, Range, Source
from refkv.policy import Policy
from refkv.reader import Registry
from refkv.refstore import ReferenceStore, bulk
from refkv.uri import file_path, file_uri
from refkv.uri import resolve as resolve_reference

if TYPE_CHECKING:
    from refkv import _core

type Part = tuple[int, int] | tuple[int, int, int] | tuple[Literal["object"], str, int, int] | bytes
"""A part of an output's reference: (offset, length) of source 0, the file a file run read;
(source, offset, length) of data source `source` (from 1, the core's numbering); ("object", key,
offset, length) of a store run's object `key`; or literal bytes."""

type Ref = tuple[int, int, int] | bytes
"""A part of a reference numbered by the source table (`Output.table`): (source, offset, length)
or bytes."""

@dataclass
class Output:
    """A zarrifier's output: its url sources, the data sources after them, and the entries (§1.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>, §1.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>). A file's output has one
    url source, source 0, the file at `url`; a store's (`store`), one per object of the store at
    `url` its references name (§1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), and no
    source 0."""

    url: str
    bytes_entries: dict[str, bytes] = field(default_factory=dict)
    refs: dict[str, list[Part]] = field(default_factory=dict)
    summary: dict[str, object] = field(default_factory=dict)
    # The data sources 1, 2, ... in order of first use (§1.2
    # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), and their indexes.
    data: dict[bytes, int] = field(default_factory=dict)
    # The documents under these prefixes are read only when asked for, like chunks:
    # those of the source metadata node, and of nodes a profile has one of per tile.
    lazy: tuple[str, ...] = ("refkv_source/",)
    # Source 0's pins (§1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>),
    # and the CRC-32C of a url source's bytes, when the
    # ranges are to carry checksums (spec/refkv.md §4.2
    # <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>); set by
    # refkv.pipeline.parse.parse_async.
    size: int | None = None
    etag: str | None = None
    checksum: Callable[[str, int, int], int] | None = None
    # The IR the output was projected from, which a plugin's layout is given (spec/layout.md
    # <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>); set by refkv.ir.
    ir: _core.Ir | None = None
    # Whether this is a store run's output (a store's, or a file's read with the files beside it),
    # and the sizes of the objects its listing gave, which its url sources pin.
    store: bool = False
    sizes: dict[str, int] = field(default_factory=dict)

    def json(self, key: str, value: object) -> None:
        # UTF-8, not \u escapes: the documents are the size the budgets count, as JSON.stringify writes them.
        self.bytes_entries[key] = _json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode()

    def shared(self, value: bytes) -> tuple[int, int, int]:
        """A range of all of `value`, as a data source (§1.2
        <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): the source is
        added to the table the first time `value` is used."""
        value = bytes(value)
        i = self.data.setdefault(value, len(self.data) + 1)
        return (i, 0, len(value))

    @property
    def docs(self) -> dict[str, object]:
        """The JSON documents (the entries whose keys end in `.json`), parsed."""
        return {k: _json.loads(v) for k, v in self.bytes_entries.items() if k.endswith(".json")}

    @property
    def chunks(self) -> list[tuple[str, int]]:
        """The references as (entry key, size), in order of the entries' keys."""
        return [(k, sum(_length(p) for p in self.refs[k])) for k in sorted(self.refs, key=lambda k: k.encode())]

    @property
    def origins(self) -> dict[str, str]:
        """The object key of each reference that is one whole object (a Zarr v2 store's
        references are) whose entry key is not its object's."""
        return {k: o for k, o in self._whole_objects().items() if k != o}

    def _whole_objects(self) -> dict[str, str]:
        """Each reference that is one whole listed object (entry key -> object key): one part,
        from the object's byte 0, of its listed size (`sizes`)."""
        whole: dict[str, str] = {}
        for k, parts in self.refs.items():
            p = parts[0] if len(parts) == 1 else None
            if isinstance(p, tuple) and len(p) == 4 and p[2] == 0 and self.sizes.get(p[1]) == p[3]:
                whole[k] = p[1]
        return whole

    def table(self) -> tuple[list[str], list[bytes], dict[str, list[Ref]]]:
        """The source table and the references numbered by it, as `to_store` writes them: the
        url sources, the data sources, and each reference's parts as (source, offset, length) or
        bytes. A file's output keeps the core's numbering: source 0, then the data sources in
        order. A store's has one url source per object some reference uses, in order of first use
        (the references in order of their keys, each one's ranges in order), then the data
        sources, also in order of first use (spec/zarrify.md §1.4
        <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>; a Zarr v2 or N5
        store's objects are each one reference's, so this is one source per reference, in order
        of the entries' keys; formats/safe/spec.md §8.8
        <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#88-the-source-table>)."""
        objects, data, refs = self._numbered()
        return (object_urls(self.url, objects) if self.store else [self.url]), data, refs

    def _numbered(self) -> tuple[list[str], list[bytes], dict[str, list[Ref]]]:
        """`table`, with a store's url sources as the object keys they are the urls of (none for a
        file's output), and the references in the order `to_store` writes them."""
        if not self.store:
            refs = {k: [_file_ref(k, p) for p in self.refs[k]] for k in sorted(self.refs)}
            return [], self._data_sources(), refs
        keys = sorted(self.refs, key=lambda k: k.encode())
        objects: dict[str, int] = {}
        for k in keys:
            for p in self.refs[k]:
                if isinstance(p, tuple) and len(p) == 4:
                    objects.setdefault(p[1], len(objects))
        data: dict[int, int] = {}
        out: dict[str, list[Ref]] = {}
        for k in keys:
            ranges: list[Ref] = []
            for p in self.refs[k]:
                if isinstance(p, (bytes, bytearray)):
                    ranges.append(bytes(p))
                elif len(p) == 4:
                    ranges.append((objects[p[1]], p[2], p[3]))
                elif len(p) == 3:
                    i = data.setdefault(p[0], len(objects) + len(data))
                    ranges.append((i, p[1], p[2]))
                else:
                    raise AssertionError(f"{k}: a reference to source 0 in a store's output")
            out[k] = ranges
        by_index = {i: value for value, i in self.data.items()}
        return list(objects), [by_index[i] for i in data], out

    def _data_sources(self) -> list[bytes]:
        """The data sources in the order of their indexes, 1, 2, ..."""
        values = [value for value, _ in sorted(self.data.items(), key=lambda item: item[1])]
        if [self.data[v] for v in values] != list(range(1, len(values) + 1)):
            raise AssertionError("data sources out of order")
        return values

    @property
    def sources(self) -> list[str]:
        """The url sources (`table`)."""
        return self.table()[0]

    def to_store(self, *, policy: Policy | None = None, registry: Registry | None = None,
                 info: dict[str, object] | None = None) -> ReferenceStore:
        """The output as a `refkv.ReferenceStore` (`reference_store`), which `save_vzip` writes as
        its archive: the one path to disk of every output. Its sources and references are
        `table`'s; a url source pins its size (and source 0 its ETag, when known)."""
        objects, data, table = self._numbered()
        if self.store:
            urls = object_urls(self.url, objects)
            sources = [Source(url=u, size=self.sizes.get(k)) for k, u in zip(objects, urls, strict=True)]
        else:
            sources = [Source(url=self.url, size=self.size, etag=self.etag)]
        sources += [Source(data=v) for v in data]
        refs = [(key, [Range(data=r) if isinstance(r, bytes) else Range(source=r[0], offset=r[1], length=r[2])
                       for r in ranges]) for key, ranges in table.items()]
        keys = sorted(self.bytes_entries)
        entries = [(key, self.bytes_entries[key], is_late)
                   for key, is_late in zip(keys, late(keys, self.lazy), strict=True)]
        return reference_store(refs, entries, sources, checksum=self.checksum, policy=policy, registry=registry,
                               info=info)


def _file_ref(key: str, p: Part) -> Ref:
    """A part of a file's output's reference as `table` numbers it: (offset, length) of source 0
    as (0, offset, length)."""
    if isinstance(p, (bytes, bytearray)):
        return bytes(p)
    if len(p) == 2:
        return (0, p[0], p[1])
    if len(p) == 3:
        return p
    raise AssertionError(f"{key}: a reference to a store's object in a file's output")


def _length(p: Part) -> int:
    """The length of a reference's part: the last number of a tuple, or the bytes'."""
    return len(p) if isinstance(p, (bytes, bytearray)) else p[-1]


def reference_store(refs: Iterable[tuple[str, list[Range]]], entries: Iterable[tuple[str, bytes, bool]],
                    sources: list[Source], *, checksum: Callable[[str, int, int], int] | None = None,
                    policy: Policy | None = None, registry: Registry | None = None,
                    info: dict[str, object] | None = None) -> ReferenceStore:
    """A profile output as a `refkv.ReferenceStore`, laid out as `save_vzip` writes every
    output's archive: the references (key, ranges) first, then the bytes
    entries (key, bytes, late), in the order given; a late entry is read when the
    archive opens (`read_at_open`), and every other one is compressed. With
    `checksum(url, offset, length)`, each range of a url source carries the CRC-32C
    of its bytes (spec/refkv.md §4.2
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>). The store
    reads its sources under `policy`, with the stores of `registry`."""
    def checked(r: Range) -> Range:
        if checksum is None or r.data is not None or r.crc32c is not None:
            return r
        url = sources[r.source].url
        return r if url is None else Range(r.source, r.offset, r.length, None, checksum(url, r.offset, r.length))

    mapping: dict[str, bytes | Range | Concat] = {}
    late: list[str] = []
    compressed: list[str] = []
    with bulk():
        for key, ranges in refs:
            if key in mapping:
                raise ValueError(f"duplicate key {key!r}")
            done = [checked(r) for r in ranges]
            mapping[key] = done[0] if len(done) == 1 else Concat(tuple(done))
        for key, data, is_late in entries:
            if key in mapping:
                raise ValueError(f"duplicate key {key!r}")
            mapping[key] = data
            (late if is_late else compressed).append(key)
        return ReferenceStore(mapping, sources, read_at_open=late, compressed=compressed, page_size=PAGE_SIZE,
                              policy=reading_own_files(policy, sources), registry=registry, info=info)


def reading_own_files(policy: Policy | None, sources: Iterable[Source]) -> Policy:
    """`policy` (default `Policy()`), which also lets the store a zarrifier just built read the
    local files it names: the input its caller named and the files that input led it to, each
    below the input's directory (spec/zarrify.md §1.9
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>).
    It allows the directory that holds them all, as a prefix, so that a file replaced by a link
    after the store was built is not read through it (spec/refkv.md §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy> rule 2); a store
    that also names other sources allows each of them by its URL as well, since a prefix list
    replaces rule 1, which allowed them. A saved store does not keep this: whoever opens it
    chooses (rule 1)."""
    policy = policy or Policy()
    if policy.prefixes is not None:
        return policy
    base = file_uri(Path.cwd()) + "/"
    urls = [resolve_reference(base, s.url) for s in sources if s.url is not None]
    files = [u for u in urls if u.lower().startswith("file:")]
    if not files:
        return policy
    paths = [file_path(u, allow_host=policy.allow_file_hosts) for u in files]
    directory = file_uri(os.path.commonpath([str(Path(p).parent) for p in paths]))
    if not directory.endswith("/"):  # a root's URL ends with one already: file:///
        directory += "/"
    others = dict.fromkeys(u for u in urls if not u.lower().startswith("file:"))
    return replace(policy, prefixes=(directory, *others))


type RustOutput = tuple[str, Sequence[tuple[str, bytes]], Sequence[tuple[str, Sequence[Part]]], Sequence[bytes],
                        Sequence[str], str]
"""An output as the Rust core gives it, a file run's or a store run's (`refkv._core.Out`): (url,
entries, refs, data sources, lazy prefixes, summary JSON)."""


def from_rust(t: RustOutput, sizes: dict[str, int] | None = None) -> Output:
    """(url, entries, refs, data sources, lazy prefixes, summary JSON) as an Output: a store run's
    when `sizes`, its listing's object sizes, are given, else a file run's."""
    url, entries, refs, data, lazy, summary = t
    out = Output(url, store=sizes is not None, sizes=dict(sizes or {}))
    out.bytes_entries = dict(entries)
    out.refs = {k: list[Part](v) for k, v in refs}
    out.data = {bytes(d): i + 1 for i, d in enumerate(data)}
    if len(out.data) != len(data):
        raise AssertionError("a data source given twice")
    out.lazy = tuple(lazy)
    out.summary = _json.loads(summary)
    return out
