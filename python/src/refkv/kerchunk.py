"""Reference stores to and from kerchunk's JSON references (experimental).

kerchunk's reference specification (<https://fsspec.github.io/kerchunk/spec.html>) maps keys to
inline values or to `[url]` / `[url, offset, length]`; it assumes nothing about Zarr, and neither
does this module.

- `to_kerchunk_json(store)`: a store's references as kerchunk's (version 1).
- `from_kerchunk_json(refs)`: kerchunk's references as a store, when every reference's size is
  known; `parse_kerchunk_json(refs)` gives the references unresolved, and its `resolve()` is the
  one step that reads anything: it learns the size of each object a `[url]` reference names
  (and, with `pin=True`, pins every URL source with what it learned).
"""

from __future__ import annotations

import asyncio
import base64
import datetime as dt
import json
import os
import re
from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any, Unpack

from refkv import _sync
from refkv.errors import BudgetExceeded
from refkv.pb import Range, Source
from refkv.policy import Policy
from refkv.reader import Registry, _resolver
from refkv.refstore import ReferenceStore
from refkv.translate import Located, UntranslatableError, check_drop, copied, flatten, most_common_first
from refkv.uri import resolve as resolve_reference

if TYPE_CHECKING:
    from refkv.refstore import ReferenceStoreOptions

_TEMPLATE = re.compile(r"\{\{\s*(\w+)\s*\}\}")


def to_kerchunk_json(
    store: ReferenceStore,
    path: str | os.PathLike[str] | None = None,
    *,
    copy_below: int | None = None,
    drop: Iterable[str] = (),
    exclude: Iterable[str] = (),
) -> dict[str, Any]:
    """`store`'s values as kerchunk version 1 references: bytes it holds inline (text, or
    `base64:`), and each reference as `[url, offset, length]` with an absolute URL. Written to
    `path` as JSON too, when given.

    - `copy_below`: bytes the store holds are copied when smaller; None (the default) copies all.
    - `drop`: pins and checksums to leave out (`refkv.translate.PINS`): kerchunk has no form for
      any, so a pinned or checksummed reference is an error unless its pins are dropped.
    - `exclude`: prefixes of keys to leave out, such as `"refkv_source/"`.

    Raises `refkv.translate.UntranslatableError` listing every value with no kerchunk form.
    """
    dropped = check_drop(drop)
    flat, problems = flatten(store, exclude)
    refs: dict[str, Any] = {}
    for key, v in flat.items():
        if isinstance(v, bytes):
            if copied(key, v, copy_below, problems):
                refs[key] = _inline(v)
        elif lost := v.checks() - dropped:
            problems[key] = f"{', '.join(sorted(lost))} with no kerchunk form (drop={sorted(lost)} leaves them out)"
        else:
            refs[key] = [v.url, v.offset, v.length]
    if problems:
        raise UntranslatableError("kerchunk", problems)
    out = {"version": 1, "refs": refs}
    if path is not None:
        with open(path, "w") as f:
            json.dump(out, f)
    return out


def _inline(data: bytes) -> str:
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = None
    if text is not None and not text.startswith("base64:"):
        return text
    return "base64:" + base64.b64encode(data).decode("ascii")


@dataclass
class Unresolved:
    """kerchunk references read, with nothing fetched: `values` maps each key to bytes, a range of
    a URL (`(url, offset, length)`), or the URL of a whole object whose size is unknown (`unsized`
    names those URLs). `store()` builds the store when no size is unknown; `resolve()` learns them."""

    values: dict[str, bytes | tuple[str, int, int] | str]
    url: str | None = None
    unsized: tuple[str, ...] = field(init=False)

    def __post_init__(self) -> None:
        self.unsized = tuple(sorted({v for v in self.values.values() if isinstance(v, str)}))

    def store(self, *, sizes: Mapping[str, int] | None = None, pins: Mapping[str, Source] | None = None,
              **kwargs: Unpack[ReferenceStoreOptions]) -> ReferenceStore:
        """The store of these references, the size of each whole object taken from `sizes` and
        each URL's source from `pins` when given. A ValueError names the objects of unknown size,
        which `resolve()` learns."""
        sizes = dict(sizes or {})
        if missing := [u for u in self.unsized if u not in sizes]:
            shown = ", ".join(missing[:5]) + (f" and {len(missing) - 5} more" if len(missing) > 5 else "")
            raise ValueError(f"{len(missing)} objects are referenced whole with no size: {shown}; "
                             "resolve() learns their sizes")
        ranges = {k: ((v, 0, sizes[v]) if isinstance(v, str) else v) for k, v in self.values.items()
                  if not isinstance(v, bytes)}
        urls = most_common_first(u for u, _, _ in ranges.values())
        index = {u: i for i, u in enumerate(urls)}
        mapping: dict[str, bytes | Range] = {}
        for k, v in self.values.items():
            if isinstance(v, bytes):
                mapping[k] = v
            else:
                u, o, n = ranges[k]
                mapping[k] = Range(source=index[u], offset=o, length=n)
        sources = [(pins or {}).get(u) or Source(url=u) for u in urls]
        if self.url is not None:
            kwargs.setdefault("url", self.url)
        return ReferenceStore(mapping, sources, **kwargs)

    def resolve(self, *, registry: Registry | None = None, policy: Policy | None = None, max_concurrency: int = 8,
                max_requests: int = 10_000, pin: bool = False) -> ReferenceStore:
        """`resolve_async`, run to its end."""
        return _sync.run(self.resolve_async(registry=registry, policy=policy, max_concurrency=max_concurrency,
                                            max_requests=max_requests, pin=pin))

    async def resolve_async(
        self,
        *,
        registry: Registry | None = None,
        policy: Policy | None = None,
        max_concurrency: int = 8,
        max_requests: int = 10_000,
        pin: bool = False,
    ) -> ReferenceStore:
        """The store of these references, with the size of each object referenced whole read from
        its store (one request each, at most `max_concurrency` at once, under `policy`). With
        `pin=True`, every URL is read and pinned with its size, and its ETag and last
        modification where its store gives them. More than `max_requests` requests is
        `BudgetExceeded` naming `max_requests`, which the caller may raise."""
        urls = sorted({v if isinstance(v, str) else v[0] for v in self.values.values() if not isinstance(v, bytes)}
                      if pin else set(self.unsized))
        if len(urls) > max_requests:
            raise BudgetExceeded(f"budget: more than {max_requests} objects to read the sizes of "
                                 '(limit "max_requests")', limit="max_requests")
        resolver = _resolver(registry)
        gate = asyncio.Semaphore(max_concurrency)

        async def meta(u: str) -> dict[str, Any]:
            async with gate:
                store, path = resolver.resolve(u, policy=policy)
                got = await store.get_async(path, options={"range": {"suffix": 1}})
                return dict(got.meta)

        found = dict(zip(urls, await asyncio.gather(*(meta(u) for u in urls)), strict=True))
        sizes = {u: int(m["size"]) for u, m in found.items()}
        pins = {u: _pinned(u, m) for u, m in found.items()} if pin else None
        return self.store(sizes=sizes, pins=pins, registry=registry, policy=policy)


def _pinned(url: str, meta: Mapping[str, Any]) -> Source:
    etag = meta.get("e_tag")
    if not (isinstance(etag, str) and len(etag) >= 2 and etag[0] == etag[-1] == '"'):
        etag = None  # a weak or unquoted tag is no pin (spec §5.1)
    modified = meta.get("last_modified")
    seconds = int(modified.timestamp()) if isinstance(modified, dt.datetime) else None
    return Source(url=url, size=int(meta["size"]), etag=etag, modified_not_after=seconds)


def parse_kerchunk_json(refs: Mapping[str, Any] | str | bytes, *, url: str | None = None) -> Unresolved:
    """kerchunk references (version 0 or 1, as a mapping or JSON text), read with no I/O. Version
    1's templates are filled in; its `gen` entries are not read yet (a ValueError). A relative
    URL resolves against `url`, the references' own location, when given."""
    if isinstance(refs, (str, bytes)):
        refs = json.loads(refs)
    if not isinstance(refs, Mapping):
        raise TypeError(f"kerchunk references are a JSON object, not {type(refs).__name__}")
    templates: Mapping[str, str] = {}
    if refs.get("version") == 1:
        if refs.get("gen"):
            raise ValueError("kerchunk references with `gen` entries are not read yet")
        templates = refs.get("templates") or {}
        refs = refs["refs"]

    def target(u: str) -> str:
        def fill(m: re.Match[str]) -> str:
            if m.group(1) not in templates:
                raise ValueError(f"{u!r} uses the template {m.group(1)!r}, which the references do not define")
            return templates[m.group(1)]
        u = _TEMPLATE.sub(fill, u)
        return resolve_reference(url, u) if url is not None else u

    values: dict[str, bytes | tuple[str, int, int] | str] = {}
    for key, v in refs.items():
        if isinstance(v, bytes):
            values[key] = v
        elif isinstance(v, str):
            values[key] = base64.b64decode(v[7:]) if v.startswith("base64:") else v.encode("utf-8")
        elif isinstance(v, (dict, list)) and not (isinstance(v, list) and v and isinstance(v[0], str)):
            values[key] = json.dumps(v).encode("utf-8")  # a metadata document held as JSON
        elif len(v) == 1:
            values[key] = target(v[0])
        elif len(v) == 3:
            values[key] = (target(v[0]), int(v[1]), int(v[2]))
        else:
            raise ValueError(f"{key!r}: a kerchunk reference is [url] or [url, offset, length], not {v!r}")
    return Unresolved(values, url)


def from_kerchunk_json(refs: Mapping[str, Any] | str | bytes,
                       **kwargs: Unpack[ReferenceStoreOptions]) -> ReferenceStore:
    """The store of kerchunk references whose sizes are all known (`parse_kerchunk_json(...)
    .store()`), relative URLs resolved against `url`, the store's; one with whole-object
    references needs `parse_kerchunk_json(...).resolve()`."""
    return parse_kerchunk_json(refs, url=kwargs.get("url")).store(**kwargs)


__all__ = ["Located", "Unresolved", "UntranslatableError", "from_kerchunk_json", "parse_kerchunk_json",
           "to_kerchunk_json"]
