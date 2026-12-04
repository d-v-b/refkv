"""An in-memory reference store, and its persistence as a vzip archive.

A reference store maps each key to bytes or to a reference value: the
concatenation of byte ranges of other objects, named through the store's one
source table (spec/refkv.md, Part 1
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#part-1-reference-values>). A
`ReferenceStore` holds that mapping in memory, and reads like any reference store
(`refkv.reader.ReferenceReader`); `refkv.zarr.store(store)` opens it for zarr and
xarray, as `refkv.zarr.open` does a saved archive. `save_vzip` writes it as a vzip
archive, one ZIP file (Part 2
<https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#part-2-the-zip-binding>), which
`refkv.open` reads back as a store with the same values.

`refkv.zarrify.zarrify` returns one too, for an image file or a store:

    import refkv
    from refkv.zarrify import zarrify

    store = zarrify("https://example.org/image.ome.tiff")
    store.info["format"]                # "tiff", and what the profile found
    store.get("zarr.json")              # readable now, in memory
    store.save_vzip("image.vzip")       # the archive: one serialization of the store

The workflow for virtual datasets, such as many netCDF files zarrified with
VirtualiZarr and concatenated with xarray:

    import xarray as xr
    import refkv

    store = refkv.ReferenceStore.from_virtualizarr(vds)  # vds: a virtual dataset
    ds = xr.open_zarr(refkv.zarr.store(store))  # readable now: chunks come from the files
    summary = store.save_vzip("data.vzip")  # one file: the metadata and the references
    ds = xr.open_zarr(refkv.zarr.open("data.vzip"))
"""

from __future__ import annotations

import asyncio
import bisect
import contextlib
import copy
import dataclasses
import gc
import os
import re
import types
import warnings
from collections import Counter
from collections.abc import AsyncIterator, Callable, Generator, Iterable, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any, BinaryIO, TypedDict, Unpack, override
from urllib.parse import quote

from refkv._files import replacing
from refkv._rules import late
from refkv._sync import run
from refkv.bounds import Bound, derive
from refkv.bounds import check as check_bounds
from refkv.errors import ResolutionError
from refkv.pb import Concat, Range, Reference, Source, parts
from refkv.policy import Policy, _scheme
from refkv.reader import DEFAULT_CONCURRENCY, Kind, ReferenceReader, Registry, Request, Stats, _abs_range
from refkv.uri import _PATH_SAFE, file_path, file_uri, is_uri_reference
from refkv.uri import resolve as resolve_reference
from refkv.vzip.names import INDEX_KEY, RESERVED_PREFIX, SOURCES_KEY

if TYPE_CHECKING:
    import xarray as xr

    # closed (PEP 728), which typing.TypedDict takes only from Python 3.15
    class ReferenceStoreOptions(TypedDict, total=False, closed=True):
        """`ReferenceStore`'s keyword arguments, which `ReferenceStore.from_virtualizarr` passes on."""

        url: str | None
        read_at_open: Iterable[str] | None
        compressed: Iterable[str]
        page_size: int | None
        info: Mapping[str, object] | None
        registry: Registry | None
        stats: Stats | None
        policy: Policy | None
        max_concurrency: int | None


@dataclass(frozen=True)
class Summary:
    """What `ReferenceStore.save_vzip` wrote.

    - `path`: the archive.
    - `keys`: the keys of the store (bytes and references; hidden keys not counted).
    - `references`: how many of them are references.
    - `sources`: the entries of the source table: the files the references read,
      and any literal or key sources.
    - `bytes`: the size of the archive.
    """

    path: str | os.PathLike[str]
    keys: int
    references: int
    sources: int
    bytes: int

    def __str__(self) -> str:
        return (f"{self.path}: {self.keys:,} keys, {self.references:,} of them references "
                f"to {self.sources:,} sources; {self.bytes:,} bytes")


def _page_size(page_size: int | None) -> int | None:
    if page_size is not None and (type(page_size) is not int or page_size <= 0):
        raise ValueError(f"page_size is a positive number of bytes or None, not {page_size!r}")
    return page_size


@contextlib.contextmanager
def bulk() -> Generator[None]:
    """Pauses the cyclic garbage collector, for the whole process, while
    millions of acyclic objects (a store's ranges and sources, a writer's
    records) are built: each collection would scan them all again, which made
    saving a million references take 2.5 times as long. The collector's state
    is the process's, so this is not thread-safe: a thread that leaves it while
    another is still inside turns the collector back on for both, and on exit it
    restores the state it found, over any change another thread made since."""
    enabled = gc.isenabled()
    gc.disable()
    try:
        yield
    finally:
        if enabled:
            gc.enable()


# An absolute URL's scheme and authority (RFC 3986 §3)
_ORIGIN = re.compile(r"[A-Za-z][A-Za-z0-9+.-]*://[^/?#]*")
_SCHEME = re.compile(r"[A-Za-z][A-Za-z0-9+.-]*:")  # an absolute URI's start (RFC 3986 §3.1)


def _rewrite(rewrite_urls: Mapping[str, str] | Callable[[str], str | None] | None) -> Callable[[str], str]:
    """`rewrite_urls` as a function of a URL."""
    if rewrite_urls is None:
        return lambda url: url
    if callable(rewrite_urls):
        return lambda url: rewrite_urls(url) or url
    prefixes = sorted(rewrite_urls, key=len, reverse=True)  # the longest prefix wins

    def f(url: str) -> str:
        for p in prefixes:
            if url.startswith(p):
                return rewrite_urls[p] + url[len(p):]
        return url

    return f


def _directory(base: str, prefix: str) -> str:
    """`relative_to` resolved against the archive's URL `base`: a directory's URL, ending in `/`, so
    that a local directory given by its path reference (`/data/`) and by its `file:` URL
    (`file:///data/`) are one. ValueError for a prefix that is no URI reference, or names no
    directory."""
    try:
        under = resolve_reference(base, prefix)
    except ValueError as e:
        raise ValueError(f"relative_to {prefix!r} is not a URI reference: {e}") from None
    if not under.endswith("/") or "?" in under or "#" in under:
        raise ValueError(f"relative_to {prefix!r} is not a directory's URL: it does not end in '/', or has a "
                         "query or fragment")
    return under


def _local_rest(resolved: str, under: str) -> str | None:
    """Where `resolved` and `under` are local `file:` URLs: `resolved`'s path below `under`'s, as a
    relative reference of its segments, each percent-encoded; `""` where it is not below. So spellings of one
    path compare equal (`Path.as_uri` percent-encodes `(` and `,`, which `file_uri` keeps). None
    for a URL that is not a local file's."""
    if not (resolved.startswith("file:") and under.startswith("file:")):
        return None
    try:
        path, directory = file_path(resolved), file_path(under)
    except ValueError:  # a host the reader does not take: compared as written
        return None
    directory = directory if directory.endswith(os.sep) else directory + os.sep
    # compared as the system compares paths (Windows: any case, either slash), the rest kept as written
    if not os.path.normcase(path).startswith(os.path.normcase(directory)) or len(path) == len(directory):
        return ""
    segments = re.split("|".join(map(re.escape, filter(None, (os.sep, os.altsep)))), path[len(directory):])
    return "/".join(quote(segment.encode("utf-8"), safe=_PATH_SAFE) for segment in segments)


def _under(base: str, url: str, under: str) -> str:
    """`url` relative to the directory `under` (`_directory`), where it is an absolute URL or a
    path-absolute reference that, resolved against `base`, lies below it; else `url` as it is (a
    reference already relative to the archive among them). So a local file is taken off whether it
    is named by its path (`/data/a.nii`) or by its `file:` URL."""
    if not (_SCHEME.match(url) or (url.startswith("/") and not url.startswith("//"))):
        return url
    try:
        resolved = resolve_reference(base, url)
    except ValueError:  # not a URI reference: the policy check says so
        return url
    rest = _local_rest(resolved, under)
    if rest == "":
        return url
    if rest is None:
        if not resolved.startswith(under) or resolved == under:
            return url
        rest = resolved[len(under):]
    # `./` keeps a reference that would read otherwise: as path-absolute or a network path (`/`),
    # as the archive's own query or fragment (`?`, `#`), or as a scheme (a first segment with `:`)
    return "./" + rest if rest.startswith(("/", "?", "#")) or ":" in rest.split("/", 1)[0] else rest


class ReferenceStore(ReferenceReader):
    """An in-memory reference store: each key maps to bytes or to a reference value,
    resolved through one source table.

    It reads right away: `store.get(key)`, or, for zarr and xarray,
    `xr.open_zarr(refkv.zarr.store(store))`. References are resolved with the same
    reader as a saved archive (`refkv.open`), under the same `Policy`, and with
    the same options. `save_vzip` writes it as a vzip archive.

    Build one with a constructor:

    - `refkv.zarrify.zarrify(location)`, from an image file or an N5, Zarr v2,
      OME-Zarr or SAFE store;
    - `ReferenceStore.from_virtualizarr(vds)`, from a VirtualiZarr virtual dataset;
    - `ReferenceStore(mapping, sources)`, from a mapping of keys to `bytes`, `Range`
      or `Concat` values, and the `Source` table their ranges index.

    A store never changes once it is built: it has no method that writes,
    `mapping` and `sources` are read-only views, and through `refkv.zarr` every
    zarr write or delete raises the ValueError zarr raises for a read-only store.
    To change a store, build a new one.

    Keyword arguments:

    - `url`: the base URI that relative source URLs resolve against (spec §5
      <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>). The default,
      the current directory.
    - `read_at_open`: the keys a reader fetches when it opens the store, which
      `save_vzip` places where an archive's opening request reads them. The default
      is every `zarr.json` document.
    - `compressed`: the keys of bytes values that `save_vzip` writes DEFLATE-compressed
      (spec §10.1 <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#101-structure>):
      a smaller archive, but a reader then fetches such a value whole to read any
      range of it. The default is none. Each must be a key of a bytes value.
    - `page_size`: the page index `save_vzip` writes when it is not given one (see
      `save_vzip`; the default, None, writes none).
    - `info`: what the store's builder says about it, as JSON-like values, read
      back as `store.info`; `save_vzip` does not write it. `refkv.zarrify` records
      the format and the profile's summary here.
    - `bounds`: the keys the store answers for when it is combined with other
      stores (`refkv.bounds`, `refkv.compose`). The default, None, derives them
      from the store's Zarr nodes (`refkv.bounds.derive`). They change nothing
      the store reads, and `save` does not write them.
    - `registry`, `stats`, `policy`, `max_concurrency`: how references are
      resolved, as for every reference store (`refkv.reader.ReferenceReader`). The
      default policy, `Policy()`, reads `http(s)` sources on public hosts; it refuses
      other schemes, such as `file` and `s3`, except `s3` and the like under
      a prefix the `registry` has a store for, such as the
      `ObjectStoreRegistry` given to VirtualiZarr. At most 8 requests are in
      flight by default (`max_concurrency=None` for no cap).

    `save_vzip` writes the values in the order of `mapping`, but for those of
    `read_at_open`, which it writes last, in that order too: with `read_at_open`,
    `compressed` and `page_size`, a builder decides the whole archive, byte for byte.
    """

    def __init__(
        self,
        mapping: Mapping[str, bytes | Reference],
        sources: Sequence[Source] = (),
        *,
        url: str | None = None,
        read_at_open: Iterable[str] | None = None,
        compressed: Iterable[str] = (),
        page_size: int | None = None,
        info: Mapping[str, object] | None = None,
        bounds: Iterable[Bound] | None = None,
        registry: Registry | None = None,
        stats: Stats | None = None,
        policy: Policy | None = None,
        max_concurrency: int | None = DEFAULT_CONCURRENCY,
    ) -> None:
        super().__init__(url if url is not None else file_uri(Path.cwd()) + "/",
                         registry=registry, stats=stats, policy=policy,
                         max_concurrency=max_concurrency)
        values: dict[str, bytes | Reference] = {}
        for key, v in mapping.items():
            if not isinstance(key, str):
                raise TypeError(f"keys are non-empty strings, not {key!r}")
            if not key:
                raise ValueError(f"keys are non-empty strings, not {key!r}")
            if key in (SOURCES_KEY, INDEX_KEY):
                raise ValueError(f"{key!r} is a format entry, written by `save_vzip` itself")
            if isinstance(v, (bytes, bytearray, memoryview)):
                values[key] = bytes(v)
            elif isinstance(v, (Range, Concat)):
                for r in parts(v):
                    if r.data is None and not 0 <= r.source < len(sources):
                        raise ValueError(f"{key!r}: a range uses source {r.source}; the "
                                         f"table has {len(sources)}")
                values[key] = v
            else:
                raise TypeError(f"{key!r}: a value is bytes, a Range or a Concat, "
                                f"not {type(v).__name__}")
        for s in sources:
            if not isinstance(s, Source):
                raise TypeError(f"sources are refkv.pb.Source, not {type(s).__name__}")
        self._values = values
        self._sources = list(sources)
        self._keys = sorted(k for k in values if not k.startswith(RESERVED_PREFIX))
        for name, keys in (("read_at_open", read_at_open), ("compressed", compressed)):
            if isinstance(keys, (str, bytes, bytearray, memoryview)):
                raise TypeError(f"{name} is an iterable of keys, not a single {type(keys).__name__}")
        if read_at_open is None:  # the hierarchy's documents (`refkv_core::host::late`)
            documents = [k for k in values if k.endswith("zarr.json")]
            read_at_open = [k for k, is_late in zip(documents, late(documents), strict=True) if is_late]
        self._read_at_open = frozenset(read_at_open)
        self._compressed = frozenset(compressed)
        for key in self._compressed:
            if not isinstance(values.get(key), bytes):
                raise ValueError(  # noqa: TRY004 (the key's value is wrong, not its type)
                    f"compressed names {key!r}, which is not a key of a bytes value")
        self._page_size = _page_size(page_size)
        self._info = copy.deepcopy(dict(info or {}))
        self._bounds = None if bounds is None else check_bounds(bounds)
        self._derived: tuple[Bound, ...] | None = None

    # ------------------------------------------------------------ constructors

    @classmethod
    def from_virtualizarr(
        cls,
        vds: xr.Dataset,
        *,
        rewrite_urls: Mapping[str, str] | Callable[[str], str | None] | None = None,
        **kwargs: Unpack[ReferenceStoreOptions],
    ) -> ReferenceStore:
        """The store of a VirtualiZarr virtual dataset: its Zarr v3 metadata
        (consolidated in the root `zarr.json`) and its loadable variables as
        bytes, and each chunk of a virtual variable as a reference to the bytes
        of the file that holds it.

        The metadata is what VirtualiZarr's own writers produce
        (`vds.vz.to_icechunk`, `vds.vz.to_kerchunk`), so a dataset reads back as
        it does through them. One CF detail holds for each of them, and for
        `xarray.Dataset.to_zarr` too: Zarr attributes are JSON, so `scale_factor`
        and `add_offset` lose their dtype, and xarray decodes a packed `int16`
        variable that netCDF decodes to float32 as float64 instead (CF's rule,
        pydata/xarray#8713). Cast it back if it matters, `ds["sst"].astype("float32")`,
        or compare packed values with `xr.open_zarr(..., mask_and_scale=False)`.

        - `rewrite_urls`: changes the URLs the references name, before anything
          reads them: a mapping of URL prefixes to their replacements (the
          longest matching prefix wins), or a function of a URL that returns
          its new URL (or None to keep it). For files on a public S3 bucket,
          `rewrite_urls=refkv.public_s3_url` writes `s3://bucket/key` as
          `https://bucket.s3.amazonaws.com/key`, which the default reader
          policy allows, and any reader can read, a browser included.
        - `registry`: the stores to read sources with, such as the
          `ObjectStoreRegistry` given to `open_virtual_dataset`, for private
          data. The store then reads `s3://` sources too; `save_vzip` checks them
          against the archive's readers' policy, so pass it
          `policy=Policy(schemes={"s3"})`, and give its readers the registry.
        - `read_at_open`: as for the constructor; by default, the metadata
          documents (`zarr.json`) and the chunks of indexed coordinates such as
          `time`, which xarray reads when it opens the dataset.
        - Other keyword arguments go to the `ReferenceStore` constructor:
          `compressed`, `page_size`, `info`, `policy`, `stats`, `max_concurrency`
          and `url`.
        """
        from refkv.convert import read_at_open, split_virtual_dataset  # noqa: PLC0415 (the virtualizarr extra)

        concrete, refs = split_virtual_dataset(vds)
        rewrite = _rewrite(rewrite_urls)
        refs = {k: (rewrite(u), o, n) for k, (u, o, n) in refs.items()}
        # most-used URL first: source index 0 costs nothing on the wire
        urls = [u for u, _ in Counter(u for u, _, _ in refs.values()).most_common()]
        index = {u: i for i, u in enumerate(urls)}
        mapping: dict[str, bytes | Reference] = dict(concrete)
        mapping.update((k, Range(source=index[u], offset=o, length=n))
                       for k, (u, o, n) in refs.items())
        kwargs.setdefault("read_at_open", [k for k in concrete if read_at_open(k, vds)])
        # `save_vzip` writes in the mapping's order: the bytes values, then the references, each sorted
        mapping = {k: mapping[k] for k in sorted(mapping, key=lambda k: (not isinstance(mapping[k], bytes), k))}
        return cls(mapping, [Source(url=u) for u in urls], **kwargs)

    @classmethod
    def from_store(cls, store: ReferenceReader, **kwargs: Unpack[ReferenceStoreOptions]) -> ReferenceStore:
        """A copy in memory of a saved store (a `refkv.vzip.VZipStore`, a `refkv.phkv.PhkvStore`, any
        reference store): every key, with its bytes or its reference, unresolved, and its source
        table. `save_vzip` and `save_phkv` write it with either binding, which is what
        `refkv.vzip_to_phkv` and `refkv.phkv_to_vzip` do.

        The whole store is read into memory, the directory of a vzip archive or the records of a
        phkv store; the bytes a reference points to are not read. Relative source URLs are made
        absolute against the store's URL, so the copy reads the same sources wherever it is saved:
        pass `relative_to` to `save_vzip` or `save_phkv` to write them relative again.

        What is not copied: the hidden keys of a vzip archive (the names under `__vz__/`), but
        those a `key` source names; the archive's page index, pins and the order of its entries;
        and whether a value was stored compressed (`compressed` says which keys to compress when
        it is saved). A phkv store's properties and metadata are not copied either, and the
        `Summary` of a vzip archive saved from the copy does not count the hidden keys a `key`
        source keeps, which a phkv store lists. A vzip archive opened with `resolve=False`, whose
        listing has the format entries, is a ValueError. Other keyword arguments go to the
        constructor; `url` is the store's.

        A remote phkv store costs about one lookup per key, so a store of a million keys is a
        million requests.
        """
        if getattr(store, "resolve", True) is False:
            raise ValueError("from_store copies a store as it resolves: open the archive with resolve=True")
        kwargs.setdefault("url", store.url)
        return run(cls._load(store, dict(kwargs)))

    @classmethod
    async def _load(cls, store: ReferenceReader, kwargs: dict[str, Any]) -> ReferenceStore:
        keys = [k async for k in store.list_async("")]
        values: dict[str, bytes | Reference] = {}
        for i in range(0, len(keys), 256):  # a batch at a time: a store's own limit caps its reads
            batch = keys[i : i + 256]
            found = await asyncio.gather(*(store.value_async(k) for k in batch))
            values.update({k: v for k, v in zip(batch, found, strict=True) if v is not None})
        sources = [dataclasses.replace(s, url=resolve_reference(store.url, s.url)) if s.url is not None else s
                   for s in store.sources]
        # a `key` source may name a hidden key, which `list` does not give
        hidden = sorted({s.key for s in sources if s.key is not None and s.key not in values})
        found = await asyncio.gather(*(store.raw_async(k) for k in hidden))
        values.update({k: v for k, v in zip(hidden, found, strict=True) if v is not None})
        return cls(values, sources, **kwargs)

    # ------------------------------------------------------------ inspection

    @property
    def mapping(self) -> Mapping[str, bytes | Reference]:
        """Every key and its value, as a read-only view."""
        return types.MappingProxyType(self._values)

    @property
    def read_at_open(self) -> frozenset[str]:
        """The keys a reader fetches when it opens the store, which `save_vzip` writes last
        (the constructor's `read_at_open`)."""
        return self._read_at_open

    @property
    def compressed(self) -> frozenset[str]:
        """The keys of bytes values that `save_vzip` writes DEFLATE-compressed (the
        constructor's `compressed`)."""
        return self._compressed

    @property
    def page_size(self) -> int | None:
        """The page size of the page index `save_vzip` writes when it is not given one, or
        None for no page index (the constructor's `page_size`)."""
        return self._page_size

    @property
    def info(self) -> dict[str, object]:
        """What the store's builder says about it, as a copy: changing it leaves the
        store's own unchanged. For a store from
        `refkv.zarrify.zarrify`: `format`, the profile that zarrified the
        input (such as "tiff" or "zarr2"), and the profile's summary of what it
        found, as `python -m refkv.zarrify` prints it. Empty otherwise."""
        return copy.deepcopy(self._info)

    @property
    def bounds(self) -> tuple[Bound, ...]:
        """The keys the store answers for when combined with other stores: the
        constructor's `bounds`, or those `refkv.bounds.derive` gives for its keys."""
        if self._bounds is not None:
            return self._bounds
        if self._derived is None:
            self._derived = derive(self._values)
        return self._derived

    @property
    def bounds_stated(self) -> bool:
        """Whether the constructor was given `bounds` (else they are derived)."""
        return self._bounds is not None

    def with_bounds(self, bounds: Iterable[Bound] | None) -> ReferenceStore:
        """This store with other `bounds` (None: derived), its values, sources and
        options unchanged."""
        return ReferenceStore(self._values, self._sources, url=self.url, read_at_open=self._read_at_open,
                              compressed=self._compressed, page_size=self._page_size, info=self._info,
                              bounds=bounds, registry=self.resolver, stats=self.stats,
                              policy=self.policy, max_concurrency=self.max_concurrency)

    def __eq__(self, other: object) -> bool:
        return self is other

    __hash__ = object.__hash__

    def __repr__(self) -> str:
        n = sum(not isinstance(v, bytes) for v in self._values.values())
        return (f"<ReferenceStore: {len(self._keys)} keys, {n} references, "
                f"{len(self._sources)} sources>")

    # ------------------------------------------------------------ persistence

    def _sources_to_save(self, path: str, relative_to: str | None, policy: Policy | None) -> list[Source]:
        """The source table to write at `path`, with `relative_to` taken off the URLs under it, after
        checking that the reader policy accepts every source: a ResolutionError otherwise."""
        base = file_uri(path)
        sources = self._sources
        if relative_to:
            under = _directory(base, relative_to)
            sources = [dataclasses.replace(s, url=_under(base, s.url, under)) if s.url is not None else s
                       for s in sources]
        check = policy or Policy()
        refused = []
        # Without a prefix list, the policy decides a valid absolute URL by its scheme and
        # host alone: one check per origin, not per source (a store has a source per
        # object). Each URL is still checked to be a URI reference, as resolving it does.
        by_origin: dict[str, str | None] = {}
        cache = check.prefixes is None and type(check).check is Policy.check  # not a subclass's own check
        for s in sources:
            if s.url is None:
                continue
            origin = _ORIGIN.match(s.url) if cache else None
            if origin is not None and origin[0] in by_origin and is_uri_reference(s.url):
                error = by_origin[origin[0]]
            else:
                try:
                    resolved = resolve_reference(base, s.url)
                except ValueError as e:  # not a URI reference: its own error, not its origin's
                    error = str(e)
                else:
                    try:
                        # A reader chooses whether it reads local files, which a writer cannot know:
                        # of a file: source, only its host or a prefix list is decided here.
                        if check.prefixes is None and _scheme(resolved) == "file":
                            check.check_file_host(resolved)
                        else:
                            check.check(resolved)
                        error = None
                    except (ResolutionError, ValueError) as e:
                        error = str(e)
                    if origin is not None:
                        by_origin[origin[0]] = error
            if error is not None:
                refused.append(error)
        if refused:
            whose = "the default reader policy" if policy is None else "the reader policy given"
            raise ResolutionError(f"not saving {path}: {whose} refuses {len(refused)} of its "
                                  f"{len(sources)} sources, so a reader could not read them. "
                                  f"The first: {refused[0]}")
        return sources

    def save(
        self,
        path: str | os.PathLike[str],
        *,
        page_size: int | types.EllipsisType | None = ...,
        mirror_refs: bool = True,
        relative_to: str | None = None,
        policy: Policy | None = None,
    ) -> Summary:
        """Deprecated: the name preferred one binding over the others. Call `save_vzip`,
        which this calls, with the same arguments."""
        warnings.warn("ReferenceStore.save is deprecated: refkv has no default binding, so name "
                      "the one to write. ReferenceStore.save_vzip writes the same vzip archive.",
                      DeprecationWarning, stacklevel=2)
        return self.save_vzip(path, page_size=page_size, mirror_refs=mirror_refs,
                              relative_to=relative_to, policy=policy)

    def save_vzip(
        self,
        path: str | os.PathLike[str],
        *,
        page_size: int | types.EllipsisType | None = ...,
        mirror_refs: bool = True,
        relative_to: str | None = None,
        policy: Policy | None = None,
    ) -> Summary:
        """Write the store as a vzip archive at the local `path`, and return a
        `Summary` of it. `refkv.open(path)` reads it back with the same values.

        The entries are written in the store's order (see the class), the bytes
        values of `compressed` DEFLATE-compressed. The archive replaces a file at `path` only once
        it is complete: a save that raises leaves that file as it was.

        - `page_size`: the store's `page_size` by default. None writes no page index, and a reader
          then loads the whole central directory, about 125 bytes per key, when
          it opens the archive. A number writes a page index (spec §12
          <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#12-page-index-optional>) with
          pages of about that many bytes, so a reader loads only the pages that
          hold the keys it reads. `65536` is a good value once the directory
          grows past a few MB, and matters most for an archive read over the
          network. In design/COMPARISON.md, 259,200 references opened over
          HTTP in 2 requests (115 kB) with 64 KiB pages, against 18.8 MB without
          an index; but a time series that touches every page took 8.5 s with
          the index against 7.4–7.6 s without. For a few thousand keys, leave it None.
        - `mirror_refs`: True (the default) also writes each reference's
          payload as its entry's body, so a ZIP tool that ignores extra fields
          still sees it (spec §11.3
          <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#113-reference-entries> says
          writers should); False leaves those bodies empty, a smaller archive.
        - `relative_to`: a URL prefix, such as the URL of the directory the
          archive will be served from, ending in `/`, with no query or fragment.
          Absolute source URLs and path-absolute references under it are written
          relative to it: they resolve to their sources from an archive at the
          prefix (which need not be where it is saved), so the archive and its
          sources can move together. A reference already relative is left as it is. The prefix and the URLs are compared
          resolved against the archive's URL, so a local directory, given by its
          path reference (`refkv.uri.path_reference`) or its `file:` URL, takes its
          files whether they are named by their paths or by `file:` URLs, compared
          as paths. ValueError for a prefix that is no URI reference or names no
          directory.
        - `policy`: the reader policy the sources are checked against before
          anything is written (default `Policy()`, the default reader's). A
          source it refuses raises ResolutionError (a ValueError), and nothing
          is written. The error says how to fix it: write `s3://` URLs of a
          public bucket as HTTPS
          (`ReferenceStore.from_virtualizarr(vds, rewrite_urls=refkv.public_s3_url)`),
          or pass the policy the archive's readers will use, such as
          `Policy(schemes={"s3"})`.
        """
        path = os.fspath(path)
        sources = self._sources_to_save(path, relative_to, policy)
        page_size = self._page_size if page_size is ... else _page_size(page_size)
        with bulk(), replacing(path) as f:
            refs, n_sources, _ = self._write_vzip(f, sources, mirror_refs=mirror_refs, page_size=page_size)
        return Summary(path, len(self._keys), refs, n_sources, Path(path).stat().st_size)

    def _write_vzip(self, f: BinaryIO, sources: Sequence[Source], *, mirror_refs: bool,
                    page_size: int | None, compress: bool = True) -> tuple[int, int, dict[str, int]]:
        """The archive `save_vzip` writes, written to `f`, which it only writes forward: the
        references written, the sources in its table, and the sizes of its format entries
        (`VZipWriter.format_sizes`). Without `compress`, no entry is compressed, for an archive's
        structure alone."""
        from refkv.vzip.archive import VZipWriter  # noqa: PLC0415 (`import refkv` imports no ZIP code)

        refs = 0
        with VZipWriter(f, mirror_refs=mirror_refs, page_size=page_size) as w:
            index = [w.source(s) for s in sources]  # equal sources share an index
            for k, v in self._values.items():
                if isinstance(v, bytes):
                    late, deflate = k in self._read_at_open, compress and k in self._compressed
                    if k.startswith(RESERVED_PREFIX):
                        w.add_hidden(k[len(RESERVED_PREFIX):], v, compress=deflate, late=late)
                    else:
                        w.add_bytes(k, v, compress=deflate, late=late)
                else:
                    w.add_ranges(k, [r if r.data is not None or index[r.source] == r.source else
                                     dataclasses.replace(r, source=index[r.source])
                                     for r in parts(v)])
                    refs += 1
        return refs, w.n_sources, w.format_sizes

    def save_phkv(
        self,
        path: str | os.PathLike[str],
        *,
        inline_max: int = 4096,
        page_size: int = 4096,
        relative_to: str | None = None,
        policy: Policy | None = None,
        mirror_refs: None = None,
    ) -> Summary:
        """Write the store as a standalone phkv store (spec/bindings/phkv.md
        <https://github.com/d-v-b/refkv/blob/main/spec/bindings/phkv.md>) at the local `path`, and
        return a `Summary` of it. `refkv.phkv.open(path)` reads it back with the same values. A
        lookup in a phkv store reads a few ranges of the file, however many keys it holds, where
        a vzip archive reads a page of its directory (see `save_vzip`).

        The bytes values of `compressed` are DEFLATE-compressed. The hidden values this store keeps
        under `__vz__/` are the ZIP binding's bookkeeping, not the store's keys, so they are not
        written, unless a `key` source refers to one (the reference could not be read without it),
        and then it is written as an ordinary key.
        The store replaces a file at `path` only once it is complete: a save that raises leaves that
        file as it was.

        - `inline_max`: a value whose stored bytes are at most this long is kept in its record,
          so that the lookup that finds the key reads it too.
        - `page_size`: about how many bytes of records each page of the page index holds.
        - `relative_to`, `policy`: as for `save_vzip`.
        - `mirror_refs`: `save_vzip`'s option has no meaning here, since a reference's record is its
          payload: any value other than None is a ValueError.
        """
        if mirror_refs is not None:
            raise ValueError("a phkv store has no mirror_refs: a reference's record is its payload")
        path = os.fspath(path)
        sources = self._sources_to_save(path, relative_to, policy)
        from refkv.phkv.writer import PhkvWriter  # noqa: PLC0415 (`import refkv` imports no phkv code)

        needed = {s.key for s in sources if s.key is not None}  # the hidden keys a reference reads
        refs = 0
        with bulk(), replacing(path) as f, PhkvWriter(f, inline_max=inline_max, page_size=page_size) as w:
            index = [w.source(s) for s in sources]  # equal sources share an index
            for k, v in self._values.items():
                if k.startswith(RESERVED_PREFIX) and k not in needed:
                    continue
                if isinstance(v, bytes):
                    w.add_bytes(k, v, codec="deflate" if k in self._compressed else None)
                else:
                    w.add_ranges(k, [r if r.data is not None or index[r.source] == r.source else
                                     dataclasses.replace(r, source=index[r.source])
                                     for r in parts(v)])
                    refs += 1
            n_sources = w.n_sources
        return Summary(path, len(self._keys), refs, n_sources, Path(path).stat().st_size)

    # ------------------------------------------------------------ reading

    @override
    async def _key_bytes(self, key: str, start: int, end: int) -> bytes:
        v = self._values.get(key)
        if v is None:
            raise ResolutionError(f"key source {key!r} is missing")
        if not isinstance(v, bytes):
            raise ResolutionError(f"key source {key!r} is a reference")
        if end > len(v):
            raise ResolutionError(f"key source {key!r} is shorter than {end} bytes")
        return v[start:end]

    def _visible(self, key: str) -> bytes | Reference | None:
        return None if key.startswith(RESERVED_PREFIX) else self._values.get(key)

    @override
    async def get_async(self, key: str, request: Request | None = None) -> bytes | None:
        _abs_range(0, request)  # request errors, even for missing keys
        v = self._visible(key)
        if v is None:
            return None
        if isinstance(v, bytes):
            start, end = _abs_range(len(v), request)
            return v[start:end]
        start, end = _abs_range(v.size, request)
        return await self._ref_bytes(v, start, end)

    @override
    async def value_async(self, key: str) -> bytes | Reference | None:
        return self._visible(key)

    @override
    async def _value_size(self, key: str) -> int | None:
        v = self._visible(key)
        return None if v is None else len(v) if isinstance(v, bytes) else v.size

    @override
    async def classify_async(self, key: str) -> Kind:
        v = self._visible(key)
        return "missing" if v is None else "bytes" if isinstance(v, bytes) else "reference"

    @override
    async def raw_async(self, key: str) -> bytes | None:
        """A bytes value, a hidden key's included; a reference's payload, as `save_vzip`
        writes it (spec §4.4
        <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#44-reference-payloads>), with
        the source indexes of this store's table. The format entries an archive
        holds are written by `save_vzip`, and are missing here."""
        v = self._values.get(key)
        if v is None or isinstance(v, bytes):
            return v
        ranges = parts(v)
        return ranges[0].encode() if len(ranges) == 1 else Concat(ranges).encode()

    @override
    async def list_async(self, prefix: str = "") -> AsyncIterator[str]:
        i = bisect.bisect_left(self._keys, prefix)
        while i < len(self._keys) and self._keys[i].startswith(prefix):
            yield self._keys[i]
            i += 1

    @override
    async def list_dir_async(self, prefix: str = "") -> AsyncIterator[str]:
        prefix = prefix.rstrip("/")
        prefix = prefix + "/" if prefix else ""
        seen: set[str] = set()
        async for k in self.list_async(prefix):
            child = k[len(prefix):].split("/", 1)[0]
            if child not in seen:
                seen.add(child)
                yield child


__all__ = ["ReferenceStore", "Summary"]
