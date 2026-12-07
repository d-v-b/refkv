"""The parse stage: an input read, and its profile decided, with no output made of it (`Parse`), as
`refkv.zarrify` and `refkv.build.read` both read their inputs (spec/zarrify.md
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md>).

`parse_async` reads a file by the profile its bytes choose (or by the file profile it is given), or a store
(`parse_store_async`) by its root's keys; a file whose profile reads the files beside it is a store
run over them (`parse_beside_async`). The core's run (`refkv.host.runs`) holds the IR; the built-in
output is made of it when asked for (`Parse.output_async`). Each is given the call's options as one
`refkv.pipeline.options.Options`, its `registry` the `Resolver` the caller reads the output's
sources with.

A store profile that the core does not run is a store form, a format's own code that joins the
outputs of the store's files: the `store_form` module of the profile's package
(`refkv._modules.format_module`), whose output (`Formed`) the parse holds instead of an IR.
"""

from __future__ import annotations

import asyncio
import dataclasses
from collections.abc import Awaitable, Callable, Iterable, Mapping
from typing import Any, Protocol, runtime_checkable

from refkv import _core
from refkv._modules import format_module
from refkv.errors import BudgetExceeded, Rejected
from refkv.host import Store as Listed
from refkv.host import choose_profile, hub_endpoint, hub_page, object_urls, open_store
from refkv.host.beside import VsiFiles, scope_keys
from refkv.host.inputs import is_store, local_path
from refkv.host.planner import Transport, limits_arg, open_transport
from refkv.host.runs import FileParse, NamesSiblingsError, StoreParse, chosen, chosen_store
from refkv.host.runs import parse_async as file_run_async
from refkv.host.runs import parse_store_async as store_run_async
from refkv.ir.output import Output
from refkv.pipeline.options import Dataset, Image, Options, layout_names
from refkv.policy import Policy, range_crc32c
from refkv.profiles import BESIDE, CASE, ON_DEMAND, STORE_RUN
from refkv.reader import Registry, Resolver
from refkv.refstore import ReferenceStore

__all__ = ["MAX_STORE_OBJECTS", "NOT_SUPPORTED", "STORE_READS", "Formed", "Parse", "StoreReads", "parse_async",
           "parse_beside_async", "parse_store_async", "store_output"]

NOT_SUPPORTED = "not a file of any supported format"

# The most objects a store has (spec/zarrify.md §1.4
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), which the core's store
# runs hold to and a store form, which has none, too
MAX_STORE_OBJECTS = 1 << 24

# The limits of what a store's runs read that the core's store runs hold a store to in all (§1.10
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>), and so a store form its files'
# runs: each one's message, the core's for a store, and the count of a run's reads (`FileParse.reads`) it holds
STORE_READS = {"requests": ("more than {} object reads", "requests"),
               "bytes_read": ("more than {} bytes read", "bytes")}


class StoreReads:
    """What the runs of a store form's files read in all, held to the store's limits `requests` and
    `bytes_read` (`STORE_READS`) as the core's store runs hold a store's reads: the caller's value,
    else the core's default for a store of the listed `objects` (key: size), `2^20 + 4 × o` requests
    and `2^24 + 2 × Z` bytes for `o` objects of `Z` bytes in all.

    Each file's run is given what is left of each (`allowance`) when it starts, and what it read (a
    remote file's opening read included) is added when it is done or refused (`spend`). A run past
    its allowance has read, with those done before it, more than the store's limit; and runs that
    each stay within theirs, whose counts sum past the limit, are refused once the last of them is
    added. So the store is refused exactly when its files' runs read past the limit in all, whatever
    order they run in, and with the limit the store's message names. `files`, the files a run probes
    beside its input, is the caller's for each run: a store form's file is one of the store's listed
    objects, and its run probes none."""

    def __init__(self, objects: Mapping[str, int], limits: Mapping[str, int] | None, fmt: str) -> None:
        given = limits or {}
        defaults = {"requests": (1 << 20) + 4 * len(objects), "bytes_read": (1 << 24) + 2 * sum(objects.values())}
        # the defaults saturate at 2^64 - 1, as the core's do
        self.most = {name: given.get(name, min(defaults[name], (1 << 64) - 1)) for name in STORE_READS}
        self.spent = dict.fromkeys(STORE_READS, 0)
        self.fmt = fmt

    def allowance(self) -> dict[str, int]:
        """What is left of each limit, the limits of a file's run that starts now."""
        return {name: max(0, self.most[name] - self.spent[name]) for name in STORE_READS}

    def refused(self, name: str) -> BudgetExceeded:
        """The store's refusal past its limit `name`, the message the core's store runs give."""
        what = STORE_READS[name][0].format(self.most[name])
        return BudgetExceeded(f'budget: {what} (limit "{name}")', limit=name, format=self.fmt)

    def spend(self, stats: Mapping[str, Any]) -> None:
        """Adds what a file's run read (`FileParse.reads`, its source's opening read included, or
        `StoreParse.stats` of a file read with those beside it); `BudgetExceeded` once the store's
        reads pass a limit, `requests` first."""
        for name, (_, count) in STORE_READS.items():
            self.spent[name] += int(stats[count])
        for name in STORE_READS:
            if self.spent[name] > self.most[name]:
                raise self.refused(name)


@runtime_checkable
class Formed(Protocol):
    """A store form's output: the store's hierarchy, joined from its files' outputs, which keeps no
    IR. `summary` is its profile's summary of what it found, and `noun` what its input is, as a
    message names it ("a store of DICOM files")."""

    summary: dict[str, Any]

    @property
    def noun(self) -> str: ...

    def to_store(self, *, policy: Policy | None = None, registry: Registry | None = None,
                 info: dict[str, Any] | None = None) -> ReferenceStore: ...


@dataclasses.dataclass(frozen=True)
class Parse:
    """An input parsed, with no output made of it: its profile (`fmt`), the core's parse of it
    (a file's or a store's, which holds its IR), and its built-in output when asked for
    (`output_async`), as often as asked. Reading the input and deciding its profile are done; what
    the built-in output alone reads is read when one is asked for.

    A store form's parse has no core parse (`parse` is None) and is its output already (`formed`),
    made for the `written` the parse was asked for."""

    fmt: str
    parse: FileParse | StoreParse | None
    _output: Callable[[bool], Awaitable[Output]]
    _close: Callable[[], None]
    formed: Formed | None = None

    @classmethod
    def of_form(cls, fmt: str, formed: Formed) -> Parse:
        """The parse of a store of the profile `fmt` that a store form joined into `formed`."""
        async def output(_written: bool) -> Output:
            raise TypeError(f"internal: {formed.noun} is its output already, with no IR")

        return cls(fmt, None, output, lambda: None, formed)

    async def output_async(self, written: bool = True) -> Output:
        """The built-in output, its IR and (when the call asked for checksums) its checksum
        function set. `written`: the output is written as it is; false for one only built from,
        which is not held to the payload limit with checksums."""
        return await self._output(written)

    def close(self) -> None:
        """Releases what the input was read through (a local file's mapping, and those of the
        files beside it). An output made before stays; its checksum function, which reads
        through the same, does not work after, and no other output is made."""
        self._close()


def _no_store_layouts(layouts: Iterable[Image | Dataset] | None, fmt: str) -> None:
    """Checks `layouts` for the store profile `fmt`. No store profile has a dataset layout
    (`DATASET_LAYOUTS`), and a store projection takes none, so one the registry gave would be
    refused here, not dropped."""
    if layout_names(layouts, fmt):
        raise NotImplementedError(f"{fmt}: a store profile writes no dataset layout yet")


def _resolver(registry: Registry | None) -> Resolver | None:
    """The `Resolver` of an `Options`' `registry`: the one its caller made, which reads the output's
    sources too, else one made here."""
    return registry if registry is None or isinstance(registry, Resolver) else Resolver(registry)


async def parse_store_async(location: str, options: Options, *,
                            layouts: Iterable[Image | Dataset] | None = None, written: bool = True) -> Parse:
    """The store at `location` parsed (§1.4
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>), with `options`: its
    documents read by up to `workers` requests at a time; with `checksums`, the output's ranges
    carry the CRC-32C of their bytes (spec/refkv.md §4.2
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>). A store at an http(s) URL
    is listed and read under the reader policy `policy` (default: `Policy()`), at most
    `max_objects` objects, and one under a prefix of `registry` with the store registered for it.
    The store profile is `profile`, when given (§1.7
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>), else
    the one its root keys and its store format's detectors choose (`chosen_store`);
    `layouts` the layouts it writes (`refkv.pipeline.options.layout_names`). A store of a store
    form's profile, which is joined from its files' outputs and keeps no IR, is its output already
    (`Parse.formed`, made for `written`). `chunking`: how the run cuts the store's arrays
    (default: the convention's)."""
    url, checksums, policy, chunking = options.url, options.checksums, options.policy, options.chunking
    registry = _resolver(options.registry)
    fmt = options.profile
    location = local_path(location, policy)
    if fmt is not None:
        _no_store_layouts(layouts, fmt)  # before the store is listed
    named = fmt

    def listed() -> tuple[Listed, str, _core.StoreChooser | None]:
        """The store listed, its profile, and the chooser that chose it, which its run takes; on a
        thread, whose connections are closed after."""
        store = open_store(location, url, max_objects=options.max_objects, workers=options.workers, policy=policy,
                           registry=registry)
        try:
            if named is not None:
                return store, named, None
            # a profile the core's store chooser chooses, else (in this binding) a store form's
            choice = chosen_store(store, options.limits)
            return (store, *choice) if choice is not None else (store, choose_profile(store), None)
        except BaseException:
            store.close()
            raise
        finally:
            store._release()  # noqa: SLF001 (this thread's connections)

    store, fmt, chooser = await asyncio.to_thread(listed)
    try:
        form = format_module(fmt, "store_form")
    except BaseException:
        store.close()
        raise
    if form is not None:
        reads = StoreReads(store.objects, limits_arg(options.limits), fmt)

        async def zarrify_file(where: str, named: str | None, profile: str) -> ReferenceStore:
            """The file at `where` (named `named`) of the store, zarrified by the profile `profile`,
            its run held to what is left of the store's reads (`StoreReads`)."""
            limits = {**(limits_arg(options.limits) or {}), **reads.allowance()}
            each = Options(url=named, profile=profile, checksums=checksums, policy=policy, registry=registry,
                           chunking=chunking, limits=limits)
            try:
                parsed = await parse_async(where, each, written=written)
                out = await parsed.output_async(written)
            except BudgetExceeded as e:
                if e.limit in STORE_READS:  # past what is left: the store's reads pass its limit
                    raise reads.refused(e.limit) from None
                raise
            except Rejected as e:
                if e.reads is not None:  # a file the form records as rejected read too
                    reads.spend(e.reads)
                raise
            if parsed.parse is None:
                raise TypeError(f"internal: {where} parsed as a store form's output, not a file")
            reads.spend(parsed.parse.reads if isinstance(parsed.parse, FileParse) else parsed.parse.stats)
            return await asyncio.to_thread(out.to_store, policy=policy, registry=registry,
                                           info={"format": parsed.fmt, **out.summary})

        try:
            most = (limits_arg(options.limits) or {}).get("objects", MAX_STORE_OBJECTS)
            formed = await form.store_form(store, location, url, zarrify_file, max_objects=most,
                                           checksums=checksums, workers=options.workers)
        finally:
            store.close()
        return Parse.of_form(fmt, formed)
    try:
        if named is None:
            _no_store_layouts(layouts, fmt)  # a named profile's were checked before the store was listed
        # the core's store format that runs the profile (`STORE_RUN`): the run of the profile chosen
        # (it takes the chooser), or named the profile named: the format's own, which reads the
        # store as its own alone, or a refinement of it, which rejects a store its test does not
        # claim (§1.7 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>)
        run = STORE_RUN.get(fmt, fmt)
        parsed = await store_run_async(store, run, chunking=chunking, described=options.described,
                                       limits=options.limits, named=named == run,
                                       refinement=None if fmt == run or chooser is not None else fmt, chooser=chooser)
        fmt = parsed.profile
    finally:
        store.close()
    return Parse(fmt, parsed, store_output(parsed, store, checksums), store.close)


def store_output(parsed: StoreParse, store: Listed,
                 checksums: bool) -> Callable[[bool], Awaitable[Output]]:
    """A store parse's built-in output, as `Parse` gives it: its IR set (for refkv.build, which
    reads a store's IR as a file's), and, with `checksums`, its checksum function, which reads
    `store`'s objects."""
    async def output(written: bool) -> Output:
        out = await asyncio.to_thread(parsed.output, checksums, written)
        out.ir = parsed.ir
        if checksums:
            keys = dict(zip(object_urls(store.url, list(store.objects)), store.objects, strict=True))
            out.checksum = lambda u, offset, length: range_crc32c(
                lambda o, n: store.read_range(keys[u], o, n), offset, length)
        return out

    return output


async def parse_beside_async(fmt: str, location: str, transport: Transport, options: Options,
                             within: list[str] | None = None) -> Parse:
    """The parse of the input at `location` of a profile of `BESIDE`, a file (opened as
    `transport`) read with the files beside it, with `options`: a VSI slide's `.vsi` file, whose tile files lie
    beside it (formats/vsi/spec.md §9.2
    <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#92-the-tile-files>), or a NRRD
    header file, whose data file a detached header names (formats/nrrd/spec.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#83-the-data-file>): a store
    run of the core's `fmt` format over the files, probed as the run asks for them
    (`refkv.host.beside.VsiFiles`), `connections` of them at a time. Its `url`, when given, is the
    URL of the named file's directory (ending in `/`), the store URL the output's object URLs are
    made from. `within`, when given, the keys of the input's scope (§1.9
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>,
    **Scope**; `scope_keys`): no file outside it is opened. Its `chunking` is the run's (default:
    the convention's)."""
    title, noun = BESIDE[fmt]
    store = VsiFiles(location, options.url, policy=options.policy, workers=options.connections, transport=transport,
                     title=title, noun=noun, case=fmt in CASE, registry=_resolver(options.registry))
    try:
        parsed = await store_run_async(store, fmt, scope=within, chunking=options.chunking,
                                       described=options.described, limits=options.limits,
                                       named=options.profile == fmt)
    finally:
        store.close()
    return Parse(fmt, parsed, store_output(parsed, store, options.checksums), store.close_files)


async def parse_async(location: str, options: Options, *,
                      layouts: Iterable[Image | Dataset] | None = None, written: bool = True) -> Parse:
    """The parse (`Parse`) of the file at `location`, by the profile its bytes choose, or of
    the store at `location` (a URL ending in `/`, or a directory, or any location with `store`:
    `parse_store_async`), with `options`; for the file at `location`
    by the file profile `profile`, when given, its first bytes untested (§1.7
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>).

    Source 0 pins the file's size, and its ETag when every response gave the
    same strong one and the output names the URL that was read (§1.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>). With
    `checksums`, the output's ranges of source 0 carry the CRC-32C of their
    bytes (spec/refkv.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>),
    which reads them. `policy` is the reader policy a file
    or store at an http(s) URL is read under (default: `Policy()`, private hosts
    refused), and a URL under a prefix of `registry` is read with the store registered for it.
    For a file input, `connections` is how many requests run at a time to a
    remote source (default 8), and `byte_cost` the seconds of wall time the read
    planner charges a byte fetched beyond those asked (default 0.1 s per MB).
    A store's documents are read by up to `workers` requests at a time. `layouts`: the
    layouts the output holds (`refkv.pipeline.options.layout_names`). `written`: the output is
    written as it is; false for one only built from (`refkv.build.project`), which is not
    held to the payload limit with checksums (`Failed`), as the output built from it is. `scope`:
    what a file input may read besides itself (`scope_keys`); a store input, whose objects are its
    listing's, takes none. `chunking`: how the run's projection cuts the source (default: the
    convention's; `Chunking`), which the run reads for, so it is given here.

    The options that are an output's (`checksums`, `layouts`) are kept for the parse's
    `output_async`, which takes `written`; a store of a store form's profile, which keeps no IR, is
    its output already (`Parse.formed`, made for `written`)."""
    url, checksums, policy, scope, fmt = options.url, options.checksums, options.policy, options.scope, options.profile
    if options.store or (fmt is None and is_store(location)):
        if scope is not None:
            raise ValueError("a store input reads the objects its listing gives: scope is for a file input")
        return await parse_store_async(location, options, layouts=layouts, written=written)
    registry = _resolver(options.registry)
    options = dataclasses.replace(options, registry=registry)  # one Resolver, for the files beside it too
    within = None if scope is None else scope_keys(location, scope)
    location = local_path(location, policy)  # a `file:` URL, read as its path (its scope keys are the same)
    # a Hub tree's web page (§1.5 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>)
    if location.startswith(("http://", "https://")) and hub_page(location, hub_endpoint()):
        raise Rejected(f"{location} is a Hub repository's page, not a file: end it in / to zarrify the repository")
    # the names, before the file is read when the profile is named (once: `layouts` may be an iterator)
    names = layout_names(layouts, fmt) if fmt is not None else None
    transport = await asyncio.to_thread(open_transport, location, policy, registry)
    chooser = None
    if fmt is None:
        choice = await chosen(transport, options.limits)
        if choice is None:
            raise Rejected(NOT_SUPPORTED)
        fmt, chooser = choice
        names = layout_names(layouts, fmt)
    if fmt in BESIDE and fmt not in ON_DEMAND:
        return await parse_beside_async(fmt, location, transport, options, within)
    try:
        parsed = await file_run_async(location, url, transport=transport, connections=options.connections,
                                      byte_cost=options.byte_cost, fmt=fmt, chunking=options.chunking,
                                      described=options.described, limits=options.limits, chooser=chooser,
                                      named=options.profile is not None)
    except NamesSiblingsError as e:
        return await parse_beside_async(e.args[0], location, transport, options, within)

    async def output(written: bool) -> Output:
        out = await parsed.output_async(layouts=names, checksums=checksums, written=written)
        if checksums:
            out.checksum = lambda _u, offset, length: range_crc32c(
                lambda o, n: transport.get(o, o + n), offset, length)
        return out

    return Parse(parsed.fmt, parsed, output, parsed.close)
