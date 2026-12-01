"""The output of a store run of the Rust core (rust/refkv-core/src/run/store.rs; design/IR.md §4
<https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>): `StoreIrOutput`, which
`refkv.host.runs.StoreParse.output` gives (`from_rust`). It references the store's objects through
one url source per object some reference uses, its size pinned, in order of first use, and its data
sources follow (spec/zarrify.md §1.4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>). The run itself, the
listing and the reads, is the host's (`refkv.host.runs`)."""

from __future__ import annotations

import json
from collections.abc import Callable
from dataclasses import dataclass, field
from typing import Literal

from refkv import _core
from refkv._rules import late
from refkv.host import object_urls
from refkv.ir.output import reference_store
from refkv.pb import Range, Source
from refkv.policy import Policy
from refkv.reader import Registry
from refkv.refstore import ReferenceStore

type StorePart = tuple[Literal["object"], str, int, int] | tuple[int, int, int] | bytes
"""A part of a store run's reference: ("object", key, offset, length) of a store's object,
(source, offset, length) of a data source, or literal bytes."""

type Ref = tuple[int, int, int] | bytes
"""A part of a reference numbered by the source table: (source, offset, length) or bytes."""


@dataclass
class StoreIrOutput:
    """The output of a store run (`refkv._core.StoreRun.output`): bytes entries, references
    (`refs`: entry key -> its parts, each ("object", key, offset, length) of a store's
    object, (source, offset, length) of data source `source` (from 1, the core's numbering),
    or literal bytes), the data sources, the lazy prefixes and the summary. `sizes` are the
    listed objects' sizes, which the url sources pin."""

    url: str
    entries: dict[str, bytes] = field(default_factory=dict)
    refs: dict[str, list[StorePart]] = field(default_factory=dict)
    data: list[bytes] = field(default_factory=list)
    lazy: tuple[str, ...] = ("refkv_source/",)
    summary: dict[str, object] = field(default_factory=dict)
    sizes: dict[str, int] = field(default_factory=dict)
    # The CRC-32C of a url source's bytes, when the ranges are to carry checksums
    # (spec/refkv.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>);
    # set by refkv.pipeline.parse.store_output.
    checksum: Callable[[str, int, int], int] | None = None
    # The IR the output was projected from, for the layouts plugins write (spec/layout.md
    # <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>).
    ir: _core.Ir | None = None

    @property
    def docs(self) -> dict[str, object]:
        """The JSON documents (the entries whose keys end in `.json`), parsed."""
        return {k: json.loads(v) for k, v in self.entries.items() if k.endswith(".json")}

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
            if isinstance(p, tuple):  # noqa: SIM102 (nested, which narrows p to the object's part)
                if p[0] == "object" and p[2] == 0 and self.sizes.get(p[1]) == p[3]:
                    whole[k] = p[1]
        return whole

    def table(self) -> tuple[list[str], list[bytes], dict[str, list[Ref]]]:
        """The source table and the references numbered by it: one url source per object
        some reference uses, in order of first use (the references in order of their keys,
        each one's ranges in order), then the data sources, also in order of first use
        (spec/zarrify.md §1.4
        <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>; a Zarr v2
        or N5 store's objects are each one reference's, so this is one source per reference,
        in order of the entries' keys; spec/zarrify/safe.md §8.8
        <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/safe.md#88-the-source-table>).
        A reference's parts become (source, offset, length) or bytes."""
        objects, data, refs = self._numbered()
        return object_urls(self.url, objects), data, refs

    def _numbered(self) -> tuple[list[str], list[bytes], dict[str, list[Ref]]]:
        """`table`, with the url sources as the object keys they are the urls of."""
        keys = sorted(self.refs, key=lambda k: k.encode())
        objects: dict[str, int] = {}
        for k in keys:
            for p in self.refs[k]:
                if isinstance(p, tuple):  # noqa: SIM102 (nested, which narrows p to the object's part)
                    if p[0] == "object":
                        objects.setdefault(p[1], len(objects))
        data: dict[int, int] = {}
        out: dict[str, list[Ref]] = {}
        for k in keys:
            ranges: list[Ref] = []
            for p in self.refs[k]:
                if isinstance(p, (bytes, bytearray)):
                    ranges.append(bytes(p))
                elif p[0] == "object":
                    ranges.append((objects[p[1]], p[2], p[3]))
                elif len(p) == 3:
                    i = data.setdefault(p[0], len(objects) + len(data))
                    ranges.append((i, p[1], p[2]))
                else:
                    raise AssertionError(f"{k}: a reference to source 0 in a store's output")
            out[k] = ranges
        return list(objects), [self.data[i - 1] for i in data], out

    @property
    def sources(self) -> list[str]:
        """The url sources (`table`)."""
        return self.table()[0]

    def to_store(self, *, policy: Policy | None = None, registry: Registry | None = None,
                 info: dict[str, object] | None = None) -> ReferenceStore:
        """The output as a `refkv.ReferenceStore` (`refkv.ir.output.reference_store`), which
        `save_vzip` writes as its archive: the one path to disk of every output."""
        objects, data, table = self._numbered()
        urls = object_urls(self.url, objects)
        sources = [Source(url=u, size=self.sizes.get(k)) for k, u in zip(objects, urls, strict=True)] + \
            [Source(data=v) for v in data]
        refs = [(key, [Range(data=r) if isinstance(r, bytes) else Range(source=r[0], offset=r[1], length=r[2])
                       for r in ranges]) for key, ranges in table.items()]
        keys = sorted(self.entries)
        entries = [(key, self.entries[key], is_late) for key, is_late in zip(keys, late(keys, self.lazy), strict=True)]
        return reference_store(refs, entries, sources, checksum=self.checksum, policy=policy, registry=registry,
                               info=info)


def _length(p: StorePart) -> int:
    """The length of a reference's part: ("object", key, offset, length), (source, offset,
    length) or bytes."""
    return len(p) if isinstance(p, (bytes, bytearray)) else p[-1]


def from_rust(t: tuple[str, list[tuple[str, bytes]], list[tuple[str, list[StorePart]]], list[bytes], list[str], str],
              sizes: dict[str, int] | None = None) -> StoreIrOutput:
    """(url, entries, refs, data sources, lazy prefixes, summary JSON) of a store run as a
    StoreIrOutput; `sizes`, the listing's."""
    url, entries, refs, data, lazy, summary = t
    out = StoreIrOutput(url, dict(entries), lazy=tuple(lazy), summary=json.loads(summary), data=list(data),
                        sizes=dict(sizes or {}))
    for k, parts in refs:
        out.refs[k] = list(parts)
    return out
