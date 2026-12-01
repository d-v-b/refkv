"""Zarrifying image files and stores, without copying them, in vzip archives (spec/zarrify.md).

Every format (the profiles of formats/*/profile.json; docs/zarrify/README.md lists
them) goes through the IR (`refkv.ir`): the Rust core's sans-IO parser of the format, driven by
its read planner (a file) or by the store's reads (`refkv.host.runs`; a Sentinel-2 SAFE product
is either, a `.SAFE.zip` file or a `.SAFE` directory), projected to the convention's hierarchy
by the Rust core, which references the source's bytes under `refkv_source`. A run may decide the profile itself: the
core's TIFF parser finds NDPI (spec/zarrify/ndpi.md §7
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify/ndpi.md#7-ndpi-profile>), and its
Zarr v2 parser decides between Zarr v2 (spec/zarrify/zarr2.md) and OME-Zarr 0.4
(spec/zarrify/ome-zarr.md).
common holds what the profiles share, and `refkv.host` the store
machinery (§1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>–§1.6
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#16-json-documents>).

    python -m refkv.zarrify <url or path> <out.vzip> [--url <source url>] [--checksums]
        [--allow-private-hosts] [--connections N] [--byte-cost SECONDS_PER_MB] [--workers N]
        [--layout NAME [--layout-options JSON]]

`--layout` names a plugin, which writes the whole output (`refkv.layouts`; spec/layout.md
<https://github.com/d-v-b/refkv/blob/main/spec/layout.md>), from the built-in output.

Exits with status 3 if the input is rejected (or a plugin layout refused for it), with status 2 on
a usage error (such as a local directory without `--url`, which the command needs, since an
archive's readers refuse `file:` sources by default; or a layout no plugin provides), and with
status 1 if a plugin layout failed, if the reader policy
refuses the input, or a source the archive would name (such as a `--url` on a private
host without `--allow-private-hosts`): the archive is checked against the policy the
input is read under, and is not written.

In Python, `zarrify(location)` (or `zarrify_store`, for a store; `zarrify_async` and
`zarrify_store_async` from async code) returns the result as a `refkv.ReferenceStore`:
readable in memory, and written as a vzip archive by `store.save_vzip(path)`; `store.info` holds
the format and the profile's summary.

A file or a store at an http(s) URL is read under the reader policy (spec/refkv.md
§6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>): a host that is, or
resolves to, a loopback, private, link-local or special
address is refused unless the policy has `allow_private_hosts`
(`--allow-private-hosts`), and a request that would go through a proxy unless
`allow_unchecked_proxy`. Every request for the input is made under it: a file's,
and a store's listing and object reads, each redirect target checked before it is
requested.

A URL under a prefix the application registered a store for (`registry=`, as `refkv.open` takes
it), such as an `s3://` bucket's, is read with that store: a file with its `head`, `get_range` and
`get_ranges`, a store listed with its `list`, and the result reads its sources with it too.

Every url source pins its size, and the input file's source its ETag when
every response for it gave the same strong one (spec/zarrify.md §1.2
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>, §1.4
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>).
`--checksums` also records the CRC-32C of every range of a url source
(spec/refkv.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>), which
reads all the bytes the archive references: off by default.

The archive's source is the input URL, or a local file's path as a
percent-encoded URI reference (or, with --url, the given one, which is how a
local file is described by the URL it will be served from). A URL ending
in `/`, or a local directory, is a store input.
"""

from __future__ import annotations

import asyncio
import contextlib
import dataclasses
import functools
import threading
from collections.abc import Callable, Iterable
from typing import Unpack

from refkv import _sync
from refkv._core import Chunking
from refkv.errors import Failed, Rejected
from refkv.host import ListingFailed, StoreLimit
from refkv.host.inputs import local_path
from refkv.ir.output import Output
from refkv.ir.store import StoreIrOutput
from refkv.layouts import (
    Layout,
    LayoutFailed,
    LayoutRejected,
    LayoutUsageError,
    Planned,
    described,
    plan,
)
from refkv.layouts.apply import apply
from refkv.pipeline import parse as stage
from refkv.pipeline import profile_classes
from refkv.pipeline.options import Dataset, Image, Options, Source, Store, StoreOptions, ZarrifyOptions, keywords
from refkv.pipeline.profile_classes import *  # noqa: F403 (one class per profile: profile_classes.__all__)
from refkv.pipeline.read import parsed_async
from refkv.policy import Policy
from refkv.reader import Resolver
from refkv.refstore import ReferenceStore

__all__ = ["Chunking", "Dataset", "Failed", "Image", "Layout", "ListingFailed", "Rejected", "Source", "Store",
           "StoreLimit", "zarrify", "zarrify_async", "zarrify_store", "zarrify_store_async"]
__all__ += profile_classes.__all__  # the source and store classes, one per profile


# a source's or store's read options, which a call names beside it with any value but None in this
# order, raising TypeError
SOURCE_OPTIONS = ("url", "checksums", "policy", "connections", "byte_cost", "workers", "scope", "registry")


async def _zarrify_options_async(location: str, options: Options, *,
                                 layouts: Iterable[Image | Dataset] | None = None,
                                 written: bool = True) -> tuple[str, Output | StoreIrOutput | stage.Formed]:
    """`refkv.pipeline.parse.parse_async`, and the built-in output of what it parsed (a store
    form's, which it made): (format, output)."""
    parsed = await stage.parse_async(location, options, layouts=layouts, written=written)
    if parsed.formed is not None:
        return parsed.fmt, parsed.formed
    return parsed.fmt, await parsed.output_async(written)


def _zarrify_store(location: str, url: str | None = None, *, fmt: str | None = None,
                   layouts: Iterable[Image | Dataset] | None = None,
                   **opts: Unpack[StoreOptions]) -> tuple[str, StoreIrOutput]:
    """The built-in output of the store at `location`, the caller's thread waiting for it
    (`refkv._sync.run`), for a store the core reads: a store form's store is joined in
    `zarrify_async`'s path alone."""
    options = Options(url=url, profile=fmt, store=True, **keywords("_zarrify_store", StoreOptions.__optional_keys__,
                                                                  opts))
    fmt, out = _sync.run(_zarrify_options_async(location, options, layouts=layouts))
    if isinstance(out, Output):
        raise TypeError("internal: a store run gave a file's output")
    if not isinstance(out, StoreIrOutput):
        raise TypeError(f"{out.noun} has no IR output: zarrify it with zarrify_store")
    return fmt, out


def _zarrify(location: str, url: str | None = None, *, fmt: str | None = None,
             layouts: Iterable[Image | Dataset] | None = None,
             **opts: Unpack[ZarrifyOptions]) -> tuple[str, Output | StoreIrOutput]:
    """The built-in output of the input at `location`, the caller's thread waiting for it
    (`refkv._sync.run`), for an input the core reads: a store form's store is joined in
    `zarrify_async`'s path alone."""
    options = Options(url=url, profile=fmt, **keywords("_zarrify", ZarrifyOptions.__optional_keys__, opts))
    fmt, out = _sync.run(_zarrify_options_async(location, options, layouts=layouts))
    if not isinstance(out, (Output, StoreIrOutput)):
        raise TypeError(f"{out.noun} has no IR output: zarrify it with zarrify")
    return fmt, out


async def _built_in(parse: stage.Parse, policy: Policy | None, registry: Resolver) -> ReferenceStore:
    """The built-in output of a parsed input, as a `refkv.ReferenceStore`: its projection (or the
    output a store form made), then the store, on a thread of its own."""
    fmt = parse.fmt
    out = parse.formed if parse.formed is not None else await parse.output_async()

    def store() -> ReferenceStore:
        return out.to_store(policy=policy, registry=registry, info={"format": fmt, **out.summary})

    return await _on_own_thread(store)


async def _laid_out(planned: Planned, parse: stage.Parse, location: str, options: Options,
                    resolver: Resolver) -> ReferenceStore:
    """The output the plugin layout `planned` writes of a parsed input (spec/layout.md
    <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>), parsed with `options` (its
    `registry` the call's, read with `resolver`): the input as `refkv.build.read`
    gives it, the plugin's `write` on a thread of its own, and its output sealed
    (`refkv.layouts.apply.apply`). No output of refkv's own is built, unless the plugin asks for
    it. The input is closed when the plugin's output is made."""
    if parse.formed is not None:  # a store form's, joined from its files' outputs, with no IR
        raise LayoutRejected(f"{planned.name}: {parse.formed.noun} has no IR for a plugin layout: "
                             "name one of its files")
    # a `file:` URL, read as its path
    parsed = await parsed_async(parse, local_path(location, options.policy), options, resolver)
    try:
        info = {"format": parsed.profile, "elements": len(parsed.ir)}
        return await _on_own_thread(functools.partial(apply, planned, [parsed], info=info))
    finally:
        parsed.close()


async def _on_own_thread[T](f: Callable[..., T], *args: object) -> T:
    """`f(*args)`, run on a thread of its own: a plugin's code may call refkv's blocking API,
    zarrify itself among it, which needs the event loop's executor that `asyncio.to_thread` would
    have it hold (spec/layout.md <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>)."""
    loop = asyncio.get_running_loop()
    done: asyncio.Future[T] = loop.create_future()

    def settle(result: T | None, error: BaseException | None) -> None:
        if done.cancelled():
            return
        if error is not None:
            done.set_exception(error)
        else:
            done.set_result(result)  # type: ignore[arg-type]

    def run() -> None:
        try:
            result = f(*args)
        except Exception as e:  # noqa: BLE001 (handed to the caller)
            outcome: tuple[T | None, BaseException | None] = (None, e)
        except BaseException as e:  # noqa: BLE001 (handed on as a failure: the caller's future must settle)
            outcome = (None, LayoutFailed(described(e)))
        else:
            outcome = (result, None)
        with contextlib.suppress(RuntimeError):  # the loop is closed: nobody waits for it
            loop.call_soon_threadsafe(settle, *outcome)

    threading.Thread(target=run, name="refkv-layouts", daemon=True).start()
    return await done


def _planned(layout: object, layouts: object) -> Planned | None:
    """The plugin layout asked for, loaded and checked before the input is opened."""
    if layout is None:
        return None
    if layouts is not None:
        raise LayoutUsageError("a call names a plugin layout (layout=) or the built-in layouts (layouts=), not both: "
                               "a plugin's output is the whole output")
    return plan(layout)


async def zarrify_async(location: str | Source | Store, url: str | None = None, *,
                        layout: Layout | None = None, layouts: Iterable[Image | Dataset] | None = None,
                        **opts: Unpack[ZarrifyOptions]) -> ReferenceStore:
    """The file at `location` (a local path or `file:` URL, an http(s) URL, or a URL under a
    prefix of `registry`), by its first bytes, or
    the store at `location` (a URL ending in `/`, or a local directory by its path or `file:`
    URL), zarrified
    (spec/zarrify.md <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md>), as a
    `refkv.ReferenceStore`: the Zarr hierarchy, each chunk a reference to the
    bytes of the source that hold it; `zarrify` is the same, blocking.

        store = await zarrify_async("https://example.org/image.ome.tiff")
        store.info["format"]      # "tiff"
        store.save_vzip("image.vzip")  # the vzip archive

    The store reads in memory (`store.get`, `refkv.zarr.store(store)`), its sources
    under `policy`, and `store.save_vzip(path)` writes it as a vzip archive. `store.info`
    is `{"format": ..., **summary}`: the profile that zarrified the input (such as
    "tiff", "nifti" or "zarr2") and its summary of what it found, as `python -m
    refkv.zarrify` prints it. While the
    input's reads are in flight the event loop is free: the reads block, each on a thread of
    the run's own, and the calls into the Rust core run on those threads too.

    - `url`: the URL the archive names the source by (default: `location`, a local
      path percent-encoded as a URI reference). A local directory's is the store URL
      (ending in `/`) it is served from, or its own `file:` URL, the default (spec/zarrify.md
      §1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>).

      A `file:` URL `location` is read as the local path it names, with or without a
      `file://` store in `registry`, and gives the store that path gives: the returned
      store's policy allows the input's own files, below its directory, and no other local
      file. Saving it (`save_vzip`) still checks its sources against the policy of the
      archive's readers.
    - `checksums`: each range of a url source carries the CRC-32C of its bytes
      (spec/refkv.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>),
      which reads every byte the store references.
    - `policy`: the reader policy (spec/refkv.md §6.7
      <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>) the input is
      read under, and the store's sources after it (default `Policy()`: private
      hosts refused). `save_vzip` checks the sources against the policy the archive's
      readers will use, `Policy()` unless given: pass it this one when the
      sources are on a private host.
    - `connections`, `byte_cost`: for a file the Rust core reads (`refkv.ir`), the
      requests at a time to a remote source (default 8), and the seconds of wall
      time the read planner charges a byte fetched beyond those asked (default
      0.1 s per MB).
    - `workers`: how many of a store's documents are read at a time (default 16), for a
      store at an http(s) URL; a local directory is read one document at a time.
    - `layouts`: the layouts the hierarchy holds, `[Image()]` or `[Image(), Dataset()]`
      (`refkv.pipeline.options`); by default, the image and every dataset layout the format
      has (conventions §9 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>).
    - `scope`: what a file input may read besides itself, when it names files beside it (spec/zarrify.md
      §1.9 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>),
      such as an HDF5 file's external storage or a detached NRRD header's data file: a path, or
      several, written as `location` is (local paths, or URLs), each the input's
      directory or a file or directory below it (default: the input's directory). A file the input
      needs outside it is not opened, and the input is rejected, naming it (`out of scope: the input
      names the file "<key>"`); `scope=location` reads the input alone. Give one for an untrusted
      file in a directory that holds files it must not reach, such as other users' uploads. A
      store input takes none: its objects are its listing's.
    - `registry`: the application's object stores by URL prefix, as `refkv.open` takes them
      (`refkv.reader.Resolver`): an obspec_utils `ObjectStoreRegistry` (VirtualiZarr's), or a
      mapping such as `{"s3://my-bucket": S3Store("my-bucket", ...)}`. A file or a store under a
      registered prefix is read with its store (`head`, `get_range` and `get_ranges`; a store
      listed with `list`), which makes its own connections with its own credentials; the
      returned store reads its sources with the registry too. Registering a prefix allows its
      URLs under the policy's rule 1, as for `refkv.open`.

            registry = {"s3://my-bucket": S3Store("my-bucket", region="us-east-1")}
            store = zarrify("s3://my-bucket/data/file.nc", registry=registry)
    - `layout`: a layout a plugin writes, `Layout("acme-ome.ome06")` or `Layout(plugin)`
      (`refkv.layouts`; spec/layout.md
      <https://github.com/d-v-b/refkv/blob/main/spec/layout.md>), for a file or store input
      of a profile the plugin's `formats` name: the output is then the plugin's, written from
      the input as parsed (a `refkv.build.Parsed`) and sealed (`refkv.build.seal`); refkv's own
      output is built only where the plugin asks for it. `layouts` is None.
    - `chunking`: how refkv's convention cuts the source into chunks (`Chunking`: the edge chunk
      payload past which a chunk is copied, the frames of an MP3, MP4 or H5J chunk and of a FLAC
      shard); by default, the convention's. Another is for tests, so that small files reach the
      cases large ones do, and its output is not the convention's.

    `url` and the options besides `layout` and `layouts` (`ZarrifyOptions`) are one
    `refkv.pipeline.options.Options` once given, which the pipeline's stages read; None is each
    one's default, and a keyword `zarrify` does not take raises `TypeError`, as Python does.

    `location` may instead be a source or store class's instance, such as
    `TiffSource(url)` or `Zarr2Store(url)` (`refkv.pipeline.options`), which names the profile,
    so that the input is not tested for one, and holds the read options: `url`,
    `checksums`, `policy`, `connections`, `byte_cost`, `workers`, `scope` and `registry` are then its own, and
    passing one beside it with any value but None raises `TypeError`.

    Errors:

    - `Rejected` (`refkv.zarrify.Rejected`): no profile accepts the input, or the profile
      that reads it finds what its specification rejects (spec/zarrify.md §1.2
      <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>).
    - `refkv.errors.ResolutionError`: the reader policy refuses the input, or a request for it
      (a host, an address it resolves to, a redirect target, a `file:` URL's host), or the input
      is a URL of another scheme than http(s) or `file` that `registry` has no store for.
    - `FileNotFoundError`: a local path (or `file:` URL) that does not exist.
    - `OSError`: the input could not be read, such as an HTTP status no retry mends, a
      response of the wrong length, or a local file that changed while it was read.
      `ListingFailed` and `StoreLimit` (`refkv.zarrify`) are the two of a store: its listing
      could not be read (a network error, or a 408, 429 or 5xx status), or it lists more than
      `max_objects` objects. A registered store raises its own errors, as it raises them.
    - `Failed` (`refkv.zarrify.Failed`, a `ValueError`): refkv failed on an input it accepted, which
      is no rejection of the input (spec/zarrify.md §1.2
      <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): the output would pass
      the payload limit only with its checksums, a response did not match its request, or a bug
      of refkv's.
    - `ValueError`: a `file:` URL that names no local path (one with a query, say), or an
      argument out of range.
    - `TypeError`: a read option passed beside a source or store instance.
    - `NotImplementedError`: a layout the profile cannot write.
    - `refkv.layouts.LayoutUsageError` (a `ValueError`), `LayoutRejected` (a
      `Rejected`) and `LayoutFailed`: a plugin layout asked for wrongly, refused for this
      input, or failed."""
    given = keywords("zarrify_async", ZarrifyOptions.__optional_keys__, opts)
    planned = await _on_own_thread(_planned, layout, layouts)
    if isinstance(location, (Source, Store)):
        beside = {"url": url, **given}
        if named := [k for k in SOURCE_OPTIONS if beside.get(k) is not None]:
            raise TypeError(f"{', '.join(named)}: a source's read options are its own, "
                            f"{type(location).__name__}(location, ...)")
        options = dataclasses.replace(location.options(), chunking=given.get("chunking"))
        where = location.store_url if isinstance(location, Store) else location.location
    else:
        options = Options(url=url, **{k: v for k, v in given.items() if v is not None})
        options, where = dataclasses.replace(options, checksums=bool(options.checksums)), location
    resolver = Resolver(options.registry)
    parse = await stage.parse_async(where, dataclasses.replace(options, registry=resolver), layouts=layouts,
                                    written=planned is None)
    if planned is not None:
        return await _laid_out(planned, parse, where, options, resolver)
    return await _built_in(parse, options.policy, resolver)


def zarrify(location: str | Source | Store, url: str | None = None, *, layout: Layout | None = None,
            layouts: Iterable[Image | Dataset] | None = None, **opts: Unpack[ZarrifyOptions]) -> ReferenceStore:
    """`zarrify_async`, the caller's thread waiting for it: the same arguments, result and errors.
    Called from a coroutine on refkv's own event loop, it raises RuntimeError (await
    `zarrify_async` there)."""
    keywords("zarrify", ZarrifyOptions.__optional_keys__, opts)
    return _sync.run(zarrify_async(location, url, layout=layout, layouts=layouts, **opts))


async def zarrify_store_async(location: str, url: str | None = None, *,
                              layouts: Iterable[Image | Dataset] | None = None,
                              **opts: Unpack[StoreOptions]) -> ReferenceStore:
    """The store at `location` (§1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), zarrified: what
    `zarrify_async` does for a store, with the same `url` (a local directory's own `file:` URL
    by default),
    `checksums`, `policy`, `workers`, `layouts`, `registry` and `chunking`, and the same errors; `max_objects` caps how
    many objects the store may list (beyond it, `StoreLimit`). `workers`, `max_objects` and
    `policy` apply to a store at an http(s) URL: a local directory is read one document at a
    time, without them. The defaults are `refkv.pipeline.options.Options`' (`StoreOptions`)."""
    options = Options(url=url, store=True, **keywords("zarrify_store_async", StoreOptions.__optional_keys__, opts))
    resolver = Resolver(options.registry)
    fmt, out = await _zarrify_options_async(location, dataclasses.replace(options, registry=resolver),
                                            layouts=layouts)
    if isinstance(out, Output):
        raise TypeError("internal: a store run gave a file's output")
    return await asyncio.to_thread(out.to_store, policy=options.policy, registry=resolver,
                                   info={"format": fmt, **out.summary})


def zarrify_store(location: str, url: str | None = None, *, layouts: Iterable[Image | Dataset] | None = None,
                  **opts: Unpack[StoreOptions]) -> ReferenceStore:
    """`zarrify_store_async`, the caller's thread waiting for it, as `zarrify` waits for
    `zarrify_async`."""
    keywords("zarrify_store", StoreOptions.__optional_keys__, opts)
    return _sync.run(zarrify_store_async(location, url, layouts=layouts, **opts))
