"""The host's runs of the Rust core (design/ARCHITECTURE.md §3
<https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#3-proposal-an-intermediate-representation>):
the I/O of an input the core parses and projects, with no output made of it until one is asked
for. The core is sans-IO; the host reads what a run asks for and drives it.

- A file run (`parse_async`): the file read through the read planner (`refkv.host.planner`) and
  parsed by the Rust parser of its format (`chosen` gives it by the file's bytes), kept as a
  `FileParse`, whose `output_async` is the built-in output (`refkv.ir.output.Output`). A file that
  names siblings (`NamesSiblingsError`) is read again as a store run.
- A store run (design/IR.md §4 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>;
  rust/refkv-core/src/run/store.rs): the host lists the store and reads its objects through the
  store readers of `refkv.host` (`HttpStore`: S3 `ListObjectsV2` and range requests, every
  request under the reader policy of spec/refkv.md §6.7
  <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>; `DirStore`: a local
  directory), and drives the run:

  - `listing(store)`: the store's objects as (key, size), keys in byte order: what
    `refkv._core.StoreRun` builds the IR's directories and objects from.
  - `drive_store_async(run, store)`: the loop, as a coroutine (`drive_store` waits for it). Each
    `poll()` is a batch of requests, each for at most 16 spans of one object (a whole object
    being one span), made at most `store.workers` at a time (the concurrency of #37's prefetch
    of documents), then `complete()`.
  - `parse_store_async(store, fmt)`: a listed store run (its ignored keys given to the core),
    kept as a `StoreParse`, whose `output` is the built-in output (`refkv.ir.output.Output`):
    it references objects through one url source per object some reference uses, its size
    pinned, in order of first use, and its data sources follow (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>).

The core's store formats: `zarr2` (rust/refkv-core/src/formats/zarr2/mod.rs, formats/zarr2/spec.md),
which `refkv.zarrify` sends Zarr v2 stores to (OME-Zarr 0.4's among them, named as that refinement,
formats/ome-zarr/spec.md), `safe` (rust/refkv-core/src/formats/safe/, formats/safe/spec.md), a SAFE
product's directory form, `n5`, and `vsi` (rust/refkv-core/src/formats/vsi/, formats/vsi/spec.md),
whose run starts from the `.vsi` file alone and **probes** for its tile files: a `poll()` that
gives an empty list is a batch of probes, each key of `run.probes()` answered by `run.found(size)`
with the key's size, or None when it does not exist (`Store.probe`; `refkv.host.beside.VsiFiles`
opens the files beside the `.vsi`).
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import threading
from collections.abc import Mapping, Sequence
from concurrent.futures import ThreadPoolExecutor
from typing import Any

from refkv import _core, _json, _sync
from refkv.errors import Rejected, rejection
from refkv.host.planner import Transport, drive_async, limits_arg, new_run, open_transport
from refkv.host.stores import Store
from refkv.ir.output import Output, from_rust
from refkv.policy import Policy
from refkv.uri import path_reference


async def chosen(transport: Transport, limits: Mapping[str, int] | None = None) -> tuple[str, _core.Chooser] | None:
    """The profile of the file `transport` opened, chosen apart from parsing it (spec/zarrify.md
    §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>) by the core's
    chooser (`refkv._core.Chooser`), from the first bytes the transport holds already and what the
    chooser reads: the rest of the file's first 552 bytes, of its first 65,600 when no detector
    claims the file, and what the profiles' detectors read, each a request through the
    transport's `fetch`, as the run's own are, within the caller's `limits`. With it, the chooser,
    which the profile's run takes (`new_run`), counting those reads as its own; None when no
    profile's detector claims the file."""
    offset, held, _ = transport.head
    chooser = _core.Chooser(held if offset == 0 and held else b"", transport.size, limits_arg(limits))
    while True:
        try:
            ranges, name = chooser.step()
        except _core.Rejected as e:
            raise rejection(e) from None
        if ranges is None:
            return None if name is None else (name, chooser)
        for o, n in ranges:
            parts, dt = await asyncio.to_thread(transport.fetch, [(o, o + n)])
            if parts is None:  # a transport gives None only for a request of several ranges
                raise OSError(f"no bytes for the range [{o}, {o + n})")
            (data,) = parts
            try:
                chooser.feed(o, data, dt)
            except _core.Rejected as e:
                raise rejection(e) from None


def chosen_store(store: Store, limits: Mapping[str, int] | None = None) -> tuple[str, _core.StoreChooser] | None:
    """The profile of the listed `store`, chosen apart from parsing it (spec/zarrify.md §1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>) by the core's
    store chooser (`refkv._core.StoreChooser`): the store format its root keys choose, then that
    format's own profile or a refinement's whose detector claims the store (a Zarr v2 store is
    OME-Zarr's or not). With it, the chooser, which the profile's run takes (`parse_store_async`),
    counting the documents the detectors read as its own; None when no store format's keys choose
    the store. The documents are read within the caller's `limits`, as the run's (`StoreRun`):
    a refusal names the store format the root keys chose. It blocks: a host calls it on a
    thread."""
    chooser = _core.StoreChooser(listing(store), limits_arg(limits))
    while True:
        try:
            keys, name = chooser.step()
        except _core.Rejected as e:
            raise rejection(e, chooser.format()) from None
        if keys is None:
            return None if name is None else (name, chooser)
        for key in keys:
            chooser.feed(key, store.read(key))


class NamesSiblingsError(Exception):
    """A file that names siblings (spec/zarrify.md §1.9
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>): the
    caller starts over with a store run of the format, `args[0]`."""


def reads_of(run: _core.Run, transport: Transport) -> dict[str, int]:
    """What a file's run read through `transport`: the `requests` its read planner made and the
    `bytes` they read (`refkv._core.Run.stats`), which the limits `requests` and `bytes_read` hold
    the run to, and the read that opened a remote source (`Transport.head`), which the planner did
    not make, as one request of its bytes."""
    stats = json.loads(run.stats())
    return {"requests": int(stats["requests"]) + int(transport.remote),
            "bytes": int(stats["bytes"]) + len(transport.head[1])}


class FileParse:
    """A file parsed, and its run kept: its format, its IR, and its built-in output when asked for
    (`output_async`), as often as asked. The parse read what the IR holds and nothing for an
    output; the output's own reads (the ranges a projection copies or samples) are made the first
    time one is asked for, through the transport the file was opened with. One output is made
    at a time: a caller that may ask twice at once waits for the first (`refkv.build.project`
    does)."""

    def __init__(self, run: _core.Run, transport: Transport, fmt: str, url: str, pinned: bool,
                 connections: int | None) -> None:
        self._run = run
        self._transport = transport
        self._connections = connections
        self._pinned = pinned
        self.fmt = fmt
        self.ir: _core.Ir = run.ir()
        # what makes the references to the source's bytes: the IR and the description, shared with
        # the run and usable while the run makes an output, or after it
        self.source: _core.SourceEntries = run.source()
        # the input as its format's own class gives it, for that format's routines
        # (`refkv.routines`); None for a format that has none
        self.view: object | None = run.view()
        # the profile's description of the source
        self.description: dict[str, Any] = _json.loads(run.description())
        self.url = url
        self.size = transport.size
        # how the run's projection cuts the source, given at its start
        self.chunking: _core.Chunking = run.chunking

    @property
    def reads(self) -> dict[str, int]:
        """What the run has read, as of now, an output's own reads counted (`reads_of`)."""
        return reads_of(self._run, self._transport)

    @property
    def etag(self) -> str | None:
        """The source's ETag pin, as of now: the strong ETag every response so far gave, when
        the output names the URL that was read (`pinned`); else None. An output's own reads
        count: one of them answered with no ETag, or a weak one, leaves no pin."""
        return self._transport.etag() if self._pinned else None

    async def output_async(self, layouts: list[str] | None = None, checksums: bool = False,
                           written: bool = True) -> Output:
        """The built-in output: the IR projected by the Rust core, with the references to the
        source's bytes under refkv_source, pinning source 0's size, and its ETag when every
        response gave the same strong one. `layouts`: the layouts the projection writes beside
        the image ("dataset"; default: every one the format has); `checksums`: the host will
        record the ranges' checksums, so that a sharded array's ranges are not joined across
        inner chunks (spec/zarrify.md §2.1
        <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards>), and, when
        `written` (the output is written as it is, not only built from), a payload over the limit
        only with them is `refkv._core.Failed`, as a bug of refkv's or a response that does not
        match its request is."""
        def output() -> Output:
            try:
                return from_rust(self._run.project(self.url, layouts, bool(checksums), written))
            except _core.Rejected as e:
                raise rejection(e) from None

        try:
            try:
                self._run.begin_projection()
            except _core.Rejected as e:
                raise rejection(e) from None
            await drive_async(self._run, self._transport, self._connections)
            # the projection, and its output's conversion, on a thread: both grow with the chunks
            out = await asyncio.to_thread(output)
        except Rejected as e:
            e.reads = self.reads
            raise
        out.ir = self.ir
        out.size = self.size
        out.etag = self.etag  # after the projection's reads
        return out

    def close(self) -> None:
        """Closes the transport the file was read through (`Transport.close`): no output is made
        after, unless one was and it read all it needs."""
        self._transport.close()


async def parse_async(location: str, url: str | None = None, policy: Policy | None = None,
                      transport: Transport | None = None, connections: int | None = None,
                      byte_cost: float | None = None, fmt: str | None = None,
                      chunking: _core.Chunking | None = None, described: bool = False,
                      limits: Mapping[str, int] | None = None, chooser: _core.Chooser | None = None,
                      named: bool = False) -> FileParse:
    """The source read through the read planner and parsed by the Rust parser of its format
    (`fmt`, whose parser rejects a file that is not its profile's, else the one `chosen` gives),
    with no output made of it: a `FileParse`. `chooser`: the chooser that chose `fmt` (`chosen`),
    made with `limits`, which the run takes (given only with `fmt`). Raises
    `NamesSiblingsError` for a file that names siblings. `connections`: requests at a time to a
    remote source (default 8); `byte_cost`: seconds of wall time the planner charges a byte
    fetched (default 0.1 s per MB); `chunking`: how its projection cuts the source (default: the
    convention's; `refkv._core.Chunking`); `described`: its stored arrays are described in full
    (`refkv._core.Run.describe`); `limits`: limits of its budget, by name (`refkv._core.Run`);
    `named`: the caller named `fmt` (`refkv._core.Run.named`), so a container's profile reads the
    file as the container's, not as a specialization of it."""
    transport = transport or await asyncio.to_thread(open_transport, location, policy)
    if fmt is None:
        if chooser is not None:
            raise ValueError("a chooser is given with the profile it chose (`fmt`)")
        choice = await chosen(transport, limits)
        if choice is None:
            raise Rejected("not a file of any supported format")
        fmt, chooser = choice
    run = new_run(fmt, transport, connections, byte_cost, chunking, limits, chooser)
    if named:
        run.named()
    run.defer_projection()
    if described:
        run.describe()
    try:
        await drive_async(run, transport, connections)
    except Rejected as e:
        e.reads = reads_of(run, transport)  # what it read before it refused (`Rejected.reads`)
        raise
    fmt = run.format  # an HDF5 file the core found to be IMS is "ims", unless "hdf5" was named
    if run.beside:
        raise NamesSiblingsError(fmt)
    return FileParse(run, transport, fmt, url or (location if transport.remote else path_reference(location)),
                     url in (None, location), connections)


def listing(store: Store) -> list[tuple[str, int]]:
    """The store's objects as (key, size), keys in the order of their UTF-8 bytes."""
    return sorted(store.objects.items(), key=lambda kv: kv[0].encode("utf-8", "surrogatepass"))


def _fetch(store: Store, key: str, spans: list[tuple[int, int]]) -> list[bytes]:
    size = store.objects[key]
    if len(spans) == 1 and spans[0] == (0, size):
        return [_whole(store, key)]
    return [store.read_range(key, a, b - a) for a, b in spans]


def _whole(store: Store, key: str) -> bytes:
    """The object `key`, from what the store read already when it has it (a document kept, or
    read ahead by `Store.prefetch`, as choosing the profile does), else read now: so no
    document is read twice."""
    r = store._kept.pop(key, None) if store._kept is not None else None  # noqa: SLF001 (the store's reads)
    if r is None and store._prefetch is not None:  # noqa: SLF001 (the store's reads)
        r = store._prefetch.take(key)  # noqa: SLF001 (the store's reads)
    if r is None:
        return store.read(key)
    if r[0] is False:
        raise r[1]
    return r[1]


async def drive_store_async(run: _core.StoreRun, store: Store, workers: int | None = None,
                            fmt: str | None = None) -> None:
    """Performs the object reads a store run asks for until it is done, at most `workers`
    (default `store.workers`) at a time, without blocking the event loop: the reads and probes,
    which block, and the run's calls into the Rust core run on threads of the run's own, each of
    which closes its kept-alive connections at the end. `fmt` is the profile the run reads the store
    as (its store format, or the refinement chosen or named), which a rejection names
    (`Rejected.format`); pass it whenever it is known."""
    workers = max(1, workers or store.workers)
    loop = asyncio.get_running_loop()
    pool = ThreadPoolExecutor(workers, thread_name_prefix="refkv-read")

    def complete(results: list[list[bytes]]) -> list[tuple[int, str, list[tuple[int, int]]]] | None:
        """The batch's results given to the run, then the next batch."""
        for k, parts in enumerate(results):
            run.complete(k, parts)
        while (reqs := run.poll()) == []:
            # a batch of probes (a VSI input's tile files, formats/vsi/spec.md §9.2
            # <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#92-the-tile-files>):
            # each key answered with its size, or None when it does not exist
            for key in run.probes():
                size = store.probe(key)
                at = store.found_key(key)
                if size is not None and at != key:
                    run.found_as(size, at)
                else:
                    run.found(size)
        return reqs

    try:
        results: list[list[bytes]] = []
        while True:
            try:
                reqs = await loop.run_in_executor(pool, complete, results)
            except _core.Rejected as e:
                raise rejection(e, fmt) from None
            if reqs is None:
                return
            results = list(await asyncio.gather(*(loop.run_in_executor(pool, _fetch, store, key, spans)
                                                  for _, key, spans in reqs)))
    finally:
        # one release per thread: each task waits until every thread holds one
        barrier = threading.Barrier(workers)

        def release() -> None:
            with contextlib.suppress(threading.BrokenBarrierError):
                barrier.wait(timeout=10)
            store._release()  # noqa: SLF001 (this thread's connections)

        await asyncio.gather(*(loop.run_in_executor(pool, release) for _ in range(workers)))
        pool.shutdown(wait=False)


def drive_store(run: _core.StoreRun, store: Store, workers: int | None = None, fmt: str | None = None) -> None:
    """`drive_store_async`, the caller's thread waiting for it (`refkv._sync.run`)."""
    _sync.run(drive_store_async(run, store, workers, fmt))


class StoreParse:
    """A store parsed, and its run kept: the core's store format it was read as (`fmt`), the
    run's profile (`profile`: `ome-zarr` when it was given that refinement), its IR, the run's
    counts, and its built-in output when asked for (`output`), as often as asked. The output
    reads nothing: the IR holds what its projection needs."""

    def __init__(self, run: _core.StoreRun, fmt: str, url: str, listing_requests: int) -> None:
        self._run = run
        self.fmt = fmt
        self.url = url
        self.stats: dict[str, object] = json.loads(run.stats())
        self.profile = run.profile()  # the output's checks are the run's profile's (OME-Zarr's, say)
        self._listing_requests = listing_requests
        try:
            self.ir: _core.Ir = run.parse()
        except _core.Rejected as e:
            raise rejection(e, self.profile) from None
        # what makes the references to the store's objects, with the keys no reference names
        self.source: _core.SourceEntries = run.source()
        # the input as its format's own class gives it, for that format's routines
        # (`refkv.routines`); None for a format that has none
        self.view: object | None = run.view()
        # the profile's description of the input
        self.description: dict[str, Any] = _json.loads(run.description())
        # the objects' sizes, from the IR: the listing's, and a VSI input's files probed into it
        self.sizes: dict[str, int] = {k: n for k, _, n in self.ir.object_bases()}
        # how the run's projection cuts the store's arrays, given at its start
        self.chunking: _core.Chunking = run.chunking

    def output(self, checksums: bool = False, written: bool = True) -> Output:
        """The built-in output: the format's projection and the references to the store's
        objects under refkv_source, the summary's `listingRequests` the store's requests. A
        rejection by one of the output's checks names the run's profile. The output is
        sealed for ranges that carry checksums when `checksums` and `written` (the output is
        written as it is, not only built from: `refkv._core.Failed` for a payload over the limit
        only with them, as for a bug of refkv's or a response that does not match its request).
        It blocks, on a listing of millions of objects for long: call it on a thread."""
        try:
            t = self._run.project(self.url, bool(checksums) and written)
        except _core.Rejected as e:
            raise rejection(e, self.profile) from None
        out = from_rust(t, self.sizes)
        out.summary["listingRequests"] = self._listing_requests
        return out


async def parse_store_async(store: Store, fmt: str = "zarr2", *, scope: Sequence[str] | None = None,
                            chunking: _core.Chunking | None = None, described: bool = False,
                            limits: Mapping[str, int] | None = None, named: bool = False,
                            refinement: str | None = None, chooser: _core.StoreChooser | None = None) -> StoreParse:
    """The listed `store` parsed by the core's store format `fmt`, with no output made of it: a
    `StoreParse`. The keys its listing ignores are given to the run (the recorded ignored keys,
    which the projection records, and the empty `d/` keys, a SAFE directory's directories), and
    its objects are read at most `store.workers` at a time. A rejection names the profile the store
    is read as (`Rejected.format`): the profile chosen, or `refinement`, where given, else `fmt`.
    `scope`, when given, is the input's scope (`StoreRun.scope`): `store` is asked to probe no key
    outside it. `chunking` is how the run's projection cuts the store's arrays (default: the
    convention's), and `described` whether its stored arrays are described in full
    (`refkv._core.StoreRun.describe`), and `limits` limits of its budget, by name
    (`refkv._core.StoreRun`), and `named` whether the caller named `fmt` itself
    (`refkv._core.StoreRun.named`): the run then reads the store as `fmt`'s, not as a
    specialization of it; `refinement`, when given, the refinement of `fmt` the caller named
    (`refkv._core.StoreRun.refinement`), which the run reads the store as, rejecting one its test
    does not claim; `chooser` the store chooser that chose the store's profile, of `fmt`'s family
    and made with `limits` (`chosen_store`), which the run takes (`refkv._core.StoreRun.chosen`):
    it reads the store as the profile chosen, counting the documents the chooser read as its own,
    and neither `named` nor `refinement` is given with it (ValueError otherwise). The calls that
    block (the core's, on a listing of millions of objects) run on a thread."""

    def start() -> _core.StoreRun:
        if store._prefetch is not None:  # noqa: SLF001 (the store's reads)
            # documents read ahead (choosing the profile does): the run takes those read, and reads
            # the rest itself, so that at most `store.workers` reads are in flight
            store._prefetch.drain()  # noqa: SLF001 (the store's reads)
        try:
            if chooser is not None:
                run = _core.StoreRun.chosen(chooser, max(1, store.workers), chunking)
            else:
                run = _core.StoreRun(fmt, listing(store), max(1, store.workers), chunking, limits_arg(limits))
            if named:
                run.named()
            if refinement is not None:
                run.refinement(refinement)
            run.ignore(list(getattr(store, "ignored", [])), list(getattr(store, "folders", [])))
            if scope is not None:
                run.scope(list(scope))
            if described:
                run.describe()
        except _core.Rejected as e:
            raise rejection(e, profile) from None
        return run

    if chooser is not None and (named or refinement is not None):
        raise ValueError("a chosen store's run is given neither `named` nor `refinement`")
    if chooser is not None and chooser.format() != fmt:
        raise ValueError(f"a store run of {fmt} given the chooser of a {chooser.format()} store")
    if chooser is not None and (limits_arg(limits) or {}) != chooser.limits():
        raise ValueError("a store run's limits are its chooser's: make the chooser with them (`chosen_store`)")
    profile = (chooser.chosen() if chooser is not None else None) or refinement or fmt
    run = await asyncio.to_thread(start)
    await drive_store_async(run, store, fmt=profile)
    return await asyncio.to_thread(StoreParse, run, fmt, store.url, getattr(store, "requests", 0))
