"""Reading an input for an output built with `refkv.build`: `read`, and the `Parsed` it returns, with
the accessors that turn the IR's elements into values (the design of d-v-b/refkv#278, "Reading" and
"References and values"). A `Parsed` is what a plugin layout is given of each input.

`read` runs `zarrify`'s own parse (`refkv.pipeline.parse`), so that sniffing, siblings, pins, the reader policy and the
object stores are exactly `zarrify`'s, and stops there: it keeps the IR and the sources it
opened, and makes no output. The built-in output is `project`'s, made when it is asked for, with
the reads that output alone needs (the ranges a projection copies or samples)."""

from __future__ import annotations

import asyncio
import bisect
import concurrent.futures
import dataclasses
import functools
import os
import threading
import warnings
from collections.abc import Callable
from pathlib import Path
from typing import Any, Self, TypeVar, Unpack, cast, overload

from refkv import Range, ReferenceStore, Source, _core, _json, _sync
from refkv import open as open_archive
from refkv.entries import MERGE_GAP, SOURCE_FILE
from refkv.errors import NoIrError, RefkvError, ResolutionError
from refkv.host.inputs import is_store, local_path
from refkv.host.runs import StoreParse
from refkv.host.urls import object_url, object_urls
from refkv.ir import Ir, Kind, Unit
from refkv.ir.output import Output, reading_own_files
from refkv.ir.stored import ElementPlace, Place
from refkv.pipeline import parse as stage
from refkv.pipeline.options import Options, ReadOptions, keywords
from refkv.policy import Policy
from refkv.profiles import CONVENTION_KEY, PROFILES
from refkv.reader import Resolver
from refkv.uri import is_url, path_reference
from refkv.uri import resolve as resolve_reference

from .values import Part, Ref, Shared, Value

__all__ = ["NoIrError", "Parsed", "read", "read_async"]

_V = TypeVar("_V")

STRUCT, VALUE, DATA, DERIVED, ALIAS, GAP, OBJECT = (Kind.STRUCT, Kind.VALUE, Kind.DATA, Kind.DERIVED, Kind.ALIAS,
                                                    Kind.GAP, Kind.OBJECT)


class Parsed:
    """An input as `read` read it: its profile, its IR, its sources (each url source with its size
    as the run found it), and the accessors that turn IR elements into values.

    It holds the input open (a local file is mapped) until it is closed, so that the built-in
    output can be made of it (`refkv.build.project`). Use it as a context manager, `with
    read(...) as p:` or `async with await read_async(...) as p:`, or call `close()`: one that is
    collected unclosed releases the input then, with a `ResourceWarning`."""

    def __init__(self, parse: stage.Parse, location: str, options: Options, resolver: Resolver,
                 read_base: str | None = None) -> None:
        run = parse.parse
        if run is None:  # a store form's, joined from its files' outputs (`read` refuses it before)
            raise NoIrError(f"{location}: its run keeps no IR, so refkv.build cannot read it")
        self._fmt = parse.fmt
        # the parse keeps what the built-in output reads through (a file's transport, a local
        # file's mapping among them) until this is closed
        self._parse: stage.Parse | None = parse
        # the built-in output, once asked for: made by the first to ask, which the others wait for
        self._made: concurrent.futures.Future[Output] | None = None
        self._making = threading.Lock()
        # the last error of a read of the input refkv made itself (a source's bytes, the built-in
        # output's reads), kept so that `refkv.build.apply` can tell it from a plugin's own
        self._own_error: BaseException | None = None
        self._location = location
        #: the URL an output names the input by: the one `read` was given, else where it read
        self.url: str = run.url
        self.policy = options.policy
        self.registry = resolver
        # the registry `read` was given, which `seal` reads the sources with unless given its own
        self.registry_given = options.registry
        # a store's objects are read under this URL, where `read` opened them (the URL the output names
        # them by, `out.url`, may be another, given as `url`)
        # where the sources are read, made absolute now: a relative path is the working directory's
        # when `read` ran, not when the bytes are read
        cwd = path_reference(str(Path.cwd())) + "/"
        base = read_base if read_base is not None else run.url
        self._read_base = base if "://" in base or base.startswith("/") or _drive(base) else cwd + base
        self._file_place = location if "://" in location else path_reference(str(Path(location).absolute()))
        self.checksums = options.checksums
        self.max_bytes = options.max_bytes
        self._read = 0  # bytes `bytes` has read from sources
        self._ir = Ir(run.ir)
        self._source = run.source  # what makes the references to the source's bytes, kept past `close`
        # the input as its format's own class gives it (`_core.Run.view`), for its routines
        self._view: object | None = run.view
        self._description: dict[str, Any] = run.description
        #: how the run cut the input, which refkv's own output and the routines cut it with too
        #: (`refkv.build.grid` among them): `read`'s `chunking`, by default the convention's
        self.chunking: _core.Chunking = run.chunking
        # the profile the run decided, and the version of its convention, as an output's root
        # declares them
        self.profile: str = parse.fmt
        self.version: int = PROFILES[parse.fmt][1]
        if isinstance(run, StoreParse):  # every object the run listed, by key
            self._objects = sorted(run.sizes, key=lambda k: k.encode())
            urls = object_urls(run.url, self._objects)
            self.sources: tuple[Source, ...] = tuple(
                Source(url=u, size=run.sizes[k]) for k, u in zip(self._objects, urls, strict=True))
        else:
            self._objects = []
            self.sources = (Source(url=run.url, size=run.size, etag=run.etag),)
        self._index: dict[int, tuple[list[int], list[tuple[int, int, int, int | None]]]] | None = None
        self._sources_read: tuple[Source, ...] | None = None
        self.closed = False

    # ---- the input

    @property
    def ir(self) -> Ir:
        return self._ir

    def _view_as(self, cls: type[_V]) -> _V | None:
        """The input as its format's own class gives it, when that class is `cls`; else None."""
        return self._view if isinstance(self._view, cls) else None

    @property
    def description(self) -> dict[str, Any]:
        """The profile's description of the input: what its parser found of the source, as the
        profile's document specifies it (the design of d-v-b/refkv#278, "The description"), a
        copy the caller may change.

        Each profile specifies it in its own document, in the section of Part 2 titled "The
        description" (`formats/<profile>/spec.md`, with its JSON Schema beside it where it has one,
        `formats/<profile>/description.json`); python/tests/test_description_documented.py
        checks that every profile has that section."""
        return _json.copy(self._description)

    @property
    def plain_file(self) -> bool:
        """Whether the input is one file read alone: not a store, and with one source."""
        return not self._objects and len(self.sources) == 1

    def close(self) -> None:
        """Releases what reads the sources; a closed `Parsed`'s values can still be sealed without
        checksums, since its sources' sizes and pins are known. Its built-in output (`project`) is
        there if it was asked for before, and is not made after."""
        self._sources_read = None
        parse, self._parse = self._parse, None
        if parse is not None:
            parse.close()
        self.closed = True

    async def _output_async(self) -> Output:
        """The built-in output of the input, made once (`refkv.build.project`): an output only
        built from, so not held to the payload limit with checksums, which `seal` holds what is
        written to.

        It is made by a task of its own on refkv's loop, which the first to ask starts and every
        caller waits for, from any thread or loop: so one output is made, one caller at a time
        uses the run, and a caller that is cancelled stops waiting without stopping the work or
        the others. One that failed is made again when next asked for, and those waiting for it
        get its error."""
        return await asyncio.wrap_future(self._output())

    def _output(self) -> concurrent.futures.Future[Output]:
        """The future of the built-in output, its making started if it was not."""
        with self._making:
            if self._made is not None:
                return self._made
            if self._parse is None:
                raise ValueError(f"{self._location}: closed before its built-in output was asked for")
            # a future of its own, running: a waiter's cancellation, which asyncio passes on to
            # the future it waits for, neither cancels it nor reaches the task
            made: concurrent.futures.Future[Output] = concurrent.futures.Future()
            made.set_running_or_notify_cancel()
            self._made = made
            task = _sync.submit(self._make(self._parse))

        def settle(done: concurrent.futures.Future[Output]) -> None:
            error = concurrent.futures.CancelledError() if done.cancelled() else done.exception()
            if error is None:
                made.set_result(done.result())
                return
            with self._making:
                self._made = None
            made.set_exception(error)

        task.add_done_callback(settle)
        return made

    async def _make(self, parse: stage.Parse) -> Output:
        out = await parse.output_async(written=False)
        # the run's checksum function holds what read the input: `Parsed` reads its sources
        # itself, and `seal` checksums them
        out.checksum = None
        if not out.store:  # the pin, after the output's own reads
            self.sources = (dataclasses.replace(self.sources[0], etag=out.etag),)
            self._sources_read = None
        return out

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()

    async def __aenter__(self) -> Self:
        return self

    async def __aexit__(self, *_: object) -> None:
        self.close()

    def __del__(self, _warn: Callable[..., None] = warnings.warn) -> None:
        # `closed` is unset where __init__ raised before it held anything
        if not getattr(self, "closed", True):
            _warn(f"unclosed refkv.build.Parsed of {self._location!r}", ResourceWarning, stacklevel=2, source=self)
            self.close()

    # ---- elements

    def _element(self, i: object) -> int:
        if type(i) is not int or not 0 <= i < len(self._ir):
            raise KeyError(f"no element {i!r} in the IR")
        return i

    def _target(self, i: int) -> int:
        """`i`, or what it is an alias of."""
        seen = set()
        while self._ir.kind(i) == ALIAS and i not in seen:
            seen.add(i)
            t = self._ir.target(i)
            if t < 0:
                break
            i = t
        return i

    def members(self, i: int) -> list[tuple[int, int, int]]:
        """Element `i`'s data members (an alias's are its target's), each `(number, start, length)`."""
        numbers, starts, lengths, _ = self._ir.members(self._target(self._element(i)))
        return list(zip(numbers, starts, lengths, strict=True))

    def _member(self, i: int, member: object) -> tuple[int, int, int]:
        _, starts, lengths, forms = self._ir.members(self._target(i))
        if type(member) is not int or not 0 <= member < len(starts):
            raise KeyError(f"element {i} ({self._ir.path(i)!r}) has no data member {member!r}")
        return starts[member], lengths[member], forms[member]

    @functools.cached_property
    def _forms(self) -> list[str]:
        """The IR's forms by id, kept: the core writes each one's text at every call."""
        return self._ir.forms()

    def _form_text(self, form_id: int) -> str | None:
        """A form by its id, or None for the id of no form (the core's u32::MAX)."""
        return self._forms[form_id] if 0 <= form_id < len(self._forms) else None

    def form(self, i: int, member: int | None = None) -> dict[str, Any] | None:
        """The form of element `i` (or of its data member `member`), parsed, or None (spec/conventions.md
        design/IR.md §2 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>)."""
        i = self._element(i)
        text = self._ir.form(i) if member is None else self._form_text(self._member(i, member)[2])
        return None if text is None else _json.loads(text)

    def _object(self, i: int) -> int | None:
        if not self._ir.object_bases():
            return None
        at = i
        while at >= 0:
            if self._ir.kind(at) == OBJECT:
                return at
            at = self._ir.parent(at)
        return None

    def source_of(self, i: int) -> int:
        """The index in `sources` of the source that holds element `i`'s bytes: 0 for a file IR, its
        object's for a store IR (design/IR.md §4
        <https://github.com/d-v-b/refkv/blob/main/design/IR.md#4-store-irs>). ValueError for an
        element of a store IR in no object (its root, say), or in an object the run did not list."""
        o = self._object(self._target(self._element(i)))
        if o is None:
            if self._ir.object_bases():
                raise ValueError(f"{self._ir.path(i)!r} is in no object of the store")
            return 0
        # the run lists each object by its key, which a name in the IR may escape (`~`, say)
        key = self._ir.key(o)
        if (k := self._object_index.get(key)) is None:
            raise ValueError(f"the object {key!r} is not among the sources the run listed")
        return k

    def _source_space(self, i: int) -> None:
        if self._ir.kind(i) == DERIVED or self._ir.space(i) != 0:
            raise ValueError(f"{self._ir.path(i)!r} is in a derived space (the inflated bytes of another element) "
                             "or derived: no range of a source reads it")

    def reference(self, i: int, member: int | None = None) -> Value:
        """The value that reads element `i`'s bytes (or its data member `member`'s) as the profile
        reads them: a `Ref` of the source that holds them, or the parts of its form's recipe, a
        shared string as `Shared`. An alias is read by its own extent, which lies within its
        target's: an alias whose extent reaches past its target's is refused, though `unit` reads it.
        `member` is a struct's data member (`members`), not the member of a run a row of the
        chunk map names (`unit` places those). ValueError for an element that holds no bytes of a
        source, or a chunk whose form skips a filter."""
        i = self._element(i)
        path = self._ir.path(i)
        if member is not None:
            self._source_space(self._target(i))
            start, length, form_id = self._member(self._target(i), member)
            text: str | None = self._form_text(form_id)
        elif self._ir.kind(i) == ALIAS:
            start, length = self._alias_extent(i, (DATA, VALUE))
            t = self._target(i)
            text = self._ir.form(i) or self._ir.form(t)
        else:
            self._source_space(i)
            if self._ir.kind(i) not in (DATA, VALUE):
                raise ValueError(f"{path!r} is not data or a value: it holds no bytes of its own")
            start, length = self._ir.extent(i)
            text = self._ir.form(i)
        form = None if text is None else _json.loads(text)
        codec = form.get("codec") if isinstance(form, dict) else None
        if isinstance(codec, dict) and codec.get("mask"):
            raise ValueError(f"{path!r}: its form skips filters (mask {codec['mask']}), so it decodes otherwise "
                             "than its siblings")
        return self._recipe(path, self.source_of(i), start, length, form)

    def _recipe(self, path: str, source: int, start: int, length: int, form: object) -> Value:
        """The bytes `start` and `length` of source `source` as the recipe of `form` (a parsed form,
        or None) reads them: the range alone where it has none."""
        recipe = form.get("recipe") if isinstance(form, dict) else None
        if not recipe:
            return Value((Ref(self, source, start, length),))
        shared = self._ir.shared()
        parts: list[Part] = []
        # the parts of design/IR.md §2 <https://github.com/d-v-b/refkv/blob/main/design/IR.md#2-forms-and-recipes>
        for step in recipe:
            if step[0] == "src":
                o, n = int(step[1]), step[2]
                parts.append(Ref(self, source, start + o, length - o if n is None else int(n)))
            elif step[0] == "rows":
                o, stride, n, c = (int(x) for x in step[1:5])
                parts += [Ref(self, source, start + o + k * stride, n) for k in range(c)]
            elif step[0] == "shared":
                parts.append(Shared(bytes(shared[int(step[1])])))
            else:
                raise ValueError(f"{path!r}: its recipe has a part {step[0]!r} this refkv does not read")
        return Value(tuple(parts))

    def unit(self, unit: Unit) -> Value:
        """The bytes of a unit of a stored array, a row of the chunk map (`ir.units(k)`;
        spec/stored-array.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#42-rows>),
        as its chain decodes them, less the codecs the row's `skips` names (this does not refuse a
        form that skips filters, as `reference` does), each part a `Ref` of the source that holds it
        or a `Shared`:

        - its `ranges`, each of the object its key names (the parsed source for none, in a file's IR);
        - else its element's extent, in the member of a run the row's `member` names (the run's
          stride further for each member before it), read by the element's recipe: an element of
          any kind with no recipe, a struct among them, by its extent, and an alias by its own
          extent, which may reach past its target's, and its own form, else its target's;
        - with `range`, that range of the extent, taken before any recipe.

        ValueError for a unit in a derived space, which no range of a source holds: the element
        `ir.space(unit.element)` names is derived from bytes of a source, which `encoded` gives and
        the transform its form names decodes; for a unit whose element is itself derived; for a
        member of an element in no run, or past its run's count; for a range not within the element's
        extent; for an element in a run's subtree without a member; for an alias with no extent of its
        own (one that names its target alone); for bytes not within their source's size; and for a key
        that names no object the run listed, or for a null key in a store's IR."""
        if unit.ranges is not None:
            what = f"the unit at {unit.coords}"
            return Value(tuple(self._held(self.object_source(key), offset, length, what)
                               for key, offset, length in unit.ranges))
        if unit.element is None:
            raise ValueError(f"the unit at {unit.coords} names neither an element nor ranges")
        i = self._element(unit.element)
        path = self._ir.path(i)
        space = self._ir.space(i)
        if space != 0:
            raise ValueError(f"the unit at {unit.coords} lies in what {self._ir.path(space)!r} decodes to, which no "
                             "range of a source holds: `encoded` gives that element's own bytes, which the transform "
                             "its form names decodes")
        if self._ir.kind(i) == DERIVED:
            raise ValueError(f"the unit at {unit.coords} is {path!r}, derived: its bytes are what the transform its "
                             "form names decodes `encoded` to, which no range of a source holds")
        source, start, length = self._element_range(i, unit.member, unit.range, f"the unit at {unit.coords}")
        if unit.range is not None:
            return Value((Ref(self, source, start, length),))
        # an alias's own form, else its target's
        text = self._ir.form(i) or (self._ir.form(self._target(i)) if self._ir.kind(i) == ALIAS else None)
        return self._recipe(path, source, start, length, None if text is None else _json.loads(text))

    def place(self, place: Place) -> Ref:
        """The bytes at a place of a stored array's description (spec/stored-array.md §2.2
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#22-places-and-parameters>): a
        declaration, or a codec parameter's or a given fill value's `Source`. Of an `ElementPlace`, its
        element's extent (an alias's own), in the member of a run its `member` names (the run's stride
        further for each member before it), or its `range` of that; of an `ExtentPlace`, that range of
        the object its key names (the parsed source for none, in a file's IR). No recipe applies: a derived element's
        are the bytes it is derived from (`encoded`'s).

        ValueError for an element in a derived space, whose bytes are what the element
        `ir.space(element)` names decodes to; for a member of an element in no run, or past its run's
        count; for no member of an element in a run's subtree; for a range not within the element's extent; for an
        alias with no extent of its own; for bytes not within their source's size; and for a key that
        names no object the run listed, or for a null key in a store's IR."""
        if not isinstance(place, ElementPlace):
            return self._held(self.object_source(place.object), place.offset, place.length, f"the place {place}")
        i = self._element(place.element)
        what = f"the place {place}"
        if (space := self._ir.space(i)) != 0:
            raise ValueError(f"{what} lies in what {self._ir.path(space)!r} decodes to, which no range of a source "
                             "holds")
        return Ref(self, *self._element_range(i, place.member, place.range, what))

    def key_of(self, source: int) -> str | None:
        """The key of source `source` (its position in `sources`) in the store the run listed; None for
        a file's one source. KeyError for a source `sources` does not have."""
        if type(source) is not int or not 0 <= source < len(self.sources):
            raise KeyError(f"no source {source!r} among the input's")
        return self._objects[source] if self._objects else None

    def _element_range(self, i: int, member: int | None, at: tuple[int, int] | None,
                       what: str) -> tuple[int, int, int]:
        """(source, start, length) of element `i`'s bytes in its source, `what` (a unit, a place)
        named in a refusal: its extent, in member `member` of the run that holds it (the run's stride
        further for each member before it), or the range `at`, an (offset, length) of that. An alias
        has its own extent, which design/IR.md §1
        <https://github.com/d-v-b/refkv/blob/main/design/IR.md#1-elements> does not hold within its
        target's, in its target's source. ValueError for an alias with no extent of its own, a member
        of no run or past its run's count, no member of an element in a run's subtree, bytes past the
        source's size, and a range not within the extent."""
        path = self._ir.path(i)
        start, length = self._ir.extent(i)
        if self._ir.kind(i) == ALIAS and length == 0:
            # `Ir::alias` gives no extent; the aliases `finish` makes of overlapping leaves have one,
            # in space 0 with their targets
            raise ValueError(f"{what} is {path!r}, an alias of {self._ir.path(self._target(i))!r} with no extent "
                             "of its own")
        if member is not None:
            count, stride = self._run_of(i)
            if not 0 <= member < count:
                raise ValueError(f"{what} is in member {member} of a run of {count}")
            start += member * stride
        elif (root := self._run_root(i)) is not None:
            # as the checks refuse it of a place and of a row (spec/stored-array.md §5.1
            # <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#51-each-description>, §5.2
            # <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#52-the-chunk-map>)
            raise ValueError(f"{what} is {path!r}, in the run {self._ir.path(root)!r}, without its member")
        source = self.source_of(i)
        # the IR's check bounds every extent but an alias's
        self._held(source, start, length, f"{what} ({path!r})")
        if at is not None:
            offset, n = at
            if offset < 0 or n < 0 or offset + n > length:
                raise ValueError(f"{what} is the range {at} of {path!r}, which is not within its {length} bytes")
            start, length = start + offset, n
        return source, start, length

    @functools.cached_property
    def _object_index(self) -> dict[str, int]:
        """Each object the run listed, by key: its index in `sources`."""
        return {key: k for k, key in enumerate(self._objects)}

    def object_source(self, key: str | None) -> int:
        """The index in `sources` of the object a range names by its key, as a unit's ranges, a place,
        the manifest's `decoded_from` and its `parts` name it: none is a file's one source, which a
        store's IR does not have (the checks refuse a null key there, as this does). A part of a
        manifest row with `decoded_from` is a range of what that stream decodes to, not of a source,
        whatever its key. ValueError for a key the run did not list, and for none in a store."""
        if key is None:
            if self._objects:
                raise ValueError("a range names the parsed source (a null key) in a store's IR, which has none")
            return 0
        if (k := self._object_index.get(key)) is None:
            raise ValueError(f"the object {key!r} is not among the sources the run listed")
        return k

    def _run_root(self, i: int) -> int | None:
        """The root of the run whose subtree holds element `i`, or None."""
        at = i
        while at >= 0:
            if self._ir.run(at) is not None:
                return at
            at = self._ir.parent(at)
        return None

    def _run_of(self, i: int) -> tuple[int, int]:
        """The member count and stride of the run whose subtree holds element `i`."""
        if (root := self._run_root(i)) is None:
            raise ValueError(f"{self._ir.path(i)!r} is in no run, so no member of one holds it")
        return cast("tuple[int, int]", self._ir.run(root))

    def _held(self, source: int, start: int, length: int, what: str) -> Ref:
        """The range `start`, `length` of source `source`, which `what` reads: ValueError for one not
        within the source's size, where it is known."""
        size = self.sources[source].size
        if start < 0 or length < 0:
            raise ValueError(f"{what} reads [{start}, {start + length}), a range of negative offset or length")
        if size is not None and start + length > size:
            raise ValueError(f"{what} reads [{start}, {start + length}), which is not within the {size} bytes of "
                             "its source")
        return Ref(self, source, start, length)

    def span(self, i: int, member: int | None = None) -> Ref:
        """The bytes element `i` (or its data member `member`, as for `reference`) takes in its
        source, no recipe applied. ValueError for an element that holds no bytes of a source."""
        i = self._element(i)
        if member is not None:
            t = self._target(i)
            self._source_space(t)
            start, length, _ = self._member(t, member)
            return Ref(self, self.source_of(i), start, length)
        if self._ir.kind(i) == ALIAS:
            start, length = self._alias_extent(i, (DATA, VALUE, GAP))
            return Ref(self, self.source_of(i), start, length)
        self._source_space(i)
        if self._ir.kind(i) not in (DATA, VALUE, GAP):
            raise ValueError(f"{self._ir.path(i)!r} is not data or a value: it holds no bytes of its own")
        start, length = self._ir.extent(i)
        return Ref(self, self.source_of(i), start, length)

    def manifest(self) -> _core.ChunkMap:
        """What the input stores, chunk by chunk, in its sources' terms (spec/stored-array.md §4.3
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest>): a row for
        each unit of each stored array, with the array's path, the unit's coordinates, origin and
        shape, the codecs that decode it, with their parameters, the array's stored type and element
        size, and its bytes, as ranges of objects by key (`object_source` gives a key's index in
        `sources`) and bytes the IR holds, or, for a unit in a compressed stream (a deflated archive
        member), ranges of what the stream decodes to, with the stream and its transform. An array
        with no units has no rows: `ir.stored_arrays()` describes every array. An object of the Arrow
        PyCapsule interface, which pyarrow (`pa.table(p.manifest())`, without a copy), polars
        (`pl.DataFrame(p.manifest())`; `pl.from_arrow` makes it one struct Series) and DuckDB read.
        `BudgetExceeded` as `ir.manifest()` raises it past the manifest's budget, the limit
        `manifest` (by default more bytes beyond the chunk map's than 2^26 and sixteen for each byte
        of the input), and `Rejected` for a recipe past 2^64 bytes or of more runs than a reference
        payload holds."""
        return self._ir.manifest()

    def arrays(self) -> _core.ChunkMap:
        """Each array the input stores, units or none (spec/stored-array.md §4.4
        <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>): a row
        for each, with what assembling it takes that `manifest()`'s rows do not carry: its shape
        (null where the source declares no extent), its axes in the source's order, its grid (each
        axis's unit length or runs, its edge, and whether units may be left out), its fill value (the
        format's default, bytes, or a range of an object to read, as `object_source` and `bytes`
        do, or, where its `decoded_from` is set, a range of what that stream decodes to, as a
        manifest row's parts), its element size and stored type, and the key of the object that holds it and its name
        in the source's terms beside its `path`. It joins to `manifest()` on (`path`,
        `array_index`), whose nulls are equal. An object of the Arrow PyCapsule interface, which
        pyarrow (`pa.table(p.arrays())`), polars (`pl.DataFrame(p.arrays())`) and DuckDB read.
        `BudgetExceeded` as `ir.arrays()` raises it past its budget, the limit `arrays` (by default a
        charge of more than 2^26 and sixteen for each byte of the input, 128 for each row and its
        texts', fill bytes' and lists' sizes)."""
        return self._ir.arrays()

    def encoded(self, i: int) -> Ref:
        """The bytes of its source that a derived element `i` is derived from: a deflated archive
        member's stream, a compressed record. They are not the bytes the elements in its space
        are ranges of (`ir.space(j)` is `i` for such an element `j`): those exist only once these
        are decoded, by the transform the element's form names. ValueError for an element that is
        not derived from bytes of a source."""
        i = self._element(i)
        if self._ir.kind(i) != DERIVED or self._ir.space(i) != 0:
            raise ValueError(f"{self._ir.path(i)!r} is not an element derived from bytes of a source")
        start, length = self._ir.extent(i)
        return Ref(self, self.source_of(i), start, length)

    def _alias_extent(self, i: int, kinds: tuple[Kind, ...]) -> tuple[int, int]:
        """An alias's own extent, which lies within its target's, a target of one of `kinds` in a
        source's space: ValueError otherwise (an alias of a struct, which holds no bytes of its own)."""
        path = self._ir.path(i)
        t = self._target(i)
        if t == i or self._ir.kind(t) not in kinds:
            raise ValueError(f"{path!r} is an alias of {self._ir.path(t)!r}, which holds no bytes of its own")
        self._source_space(t)
        start, length = self._ir.extent(i)
        ts, tn = self._ir.extent(t)
        if not (ts <= start and start + length <= ts + tn):
            raise ValueError(f"{path!r} is an alias whose extent is not within its target's")
        return start, length

    def gaps(self) -> list[Ref]:
        """The IR's gaps, bytes of a source no element claims, as ranges of their sources."""
        kinds = self._ir.columns()["kind"]
        return [self.span(i) for i in range(len(self._ir)) if kinds[i] == GAP and self._ir.space(i) == 0]

    def _space_index(self, source: int) -> tuple[list[int], list[tuple[int, int, int, int | None]]]:
        if self._index is None:
            self._reach: dict[int, list[int]] = {}
            ir = self._ir
            by: dict[int, list[tuple[int, int, int, int | None]]] = {}
            covered: set[tuple[int, int, int]] = set()
            kinds = ir.columns()["kind"]

            def source_or_none(i: int) -> int | None:
                try:
                    return self.source_of(i)
                except ValueError:
                    return None
            for i in range(len(ir)):
                if kinds[i] == DATA and ir.space(i) == 0 and (s := source_or_none(i)) is not None:
                    a, n = ir.extent(i)
                    by.setdefault(s, []).append((a, a + n, i, None))
                    covered.add((s, a, n))
            for i in range(len(ir)):
                if kinds[i] == STRUCT and ir.space(i) == 0 and (s := source_or_none(i)) is not None:
                    _, starts, lengths, _forms = ir.members(i)
                    for k, (a, n) in enumerate(zip(starts, lengths, strict=True)):
                        if (s, a, n) not in covered:
                            by.setdefault(s, []).append((a, a + n, i, k))
            self._index = {}
            for s, spans in by.items():
                spans.sort(key=lambda t: (t[0], -t[1]))  # the inner of two spans of one start last
                self._index[s] = ([t[0] for t in spans], spans)
                ends: list[int] = []
                top = -1
                for t in spans:  # the furthest end of any span at or before each one, for element_at
                    top = max(top, t[1])
                    ends.append(top)
                self._reach[s] = ends
        return self._index.get(source, ([], []))

    def element_at(self, source: int, offset: int) -> tuple[int, int | None] | None:
        """(element, member) holding byte `offset` of source `source`: the innermost data element
        (member None), else a struct's data member no element covers; None for a byte no data
        holds, and KeyError for a source `sources` does not have."""
        if type(source) is not int or not 0 <= source < len(self.sources):
            raise KeyError(f"no source {source!r} among the input's")
        starts, spans = self._space_index(source)
        reach = self._reach.get(source, [])
        k = bisect.bisect_right(starts, offset) - 1
        while k >= 0 and reach[k] > offset:  # some span at or before k may still hold the byte
            s, e, i, member = spans[k]
            if s <= offset < e:
                return i, member
            k -= 1
        return None

    # ---- bytes

    def _read_place(self, source: int) -> str:
        """Where source `source` is read from: a store's object at its URL, a file as `read` was
        given it, which may differ from the URL its output names."""
        if self._objects:
            return object_url(self._read_base, self._objects[source])
        return self._file_place

    def _readable(self) -> tuple[Source, ...]:
        """The sources as they are read (`_read_place`), with their pins."""
        if self.closed:
            raise ValueError("the input is closed")
        if self._sources_read is None:
            if self._objects:
                self._sources_read = tuple(Source(url=self._read_place(k), size=s.size, etag=s.etag)
                                           for k, s in enumerate(self.sources))
            else:
                self._sources_read = (Source(url=self._read_place(0), size=self.sources[0].size,
                                             etag=self.sources[0].etag),)
        return self._sources_read

    def _read_ranges(self, ranges: list[tuple[int, int, int]]) -> list[bytes]:
        """The bytes of each range `(source, offset, length)` of the input's sources, read together
        under their pins and the reader policy, without counting against `max_bytes` (as `seal`
        reads them for checksums)."""
        for source, offset, length in ranges:
            if not (type(source) is int and 0 <= source < len(self.sources)) or offset < 0 or length < 0:
                raise KeyError(f"no range {(source, offset, length)!r} of the input's sources")
            size = self.sources[source].size
            if size is not None and offset + length > size:
                raise ValueError(f"bytes {offset} to {offset + length} of source {source}, past its {size}")
        runs = _runs(ranges, (self.policy or Policy()).max_coalesce_gap)  # as the reader merges them: each read once
        mapping = {str(k): Range(src, a, b - a) for k, (src, a, b) in enumerate(runs)}
        # the input's own bytes, read one run a get: a reader's limits on a `get` (rule 5) are not
        # build's, and `bytes` bounds what it reads by `max_bytes`; `seal`'s checksums read the
        # ranges its values name, however many
        rules = reading_own_files(self.policy, self._readable())  # its own files, as zarrify's store reads them
        longest = max((b - a for _, a, b in runs), default=0)
        policy = dataclasses.replace(rules, max_get_bytes=max(rules.max_get_bytes, longest),
                                     max_reads=max(rules.max_reads, 1))
        store = ReferenceStore(mapping, self._readable(), policy=policy, registry=self.registry)

        async def each() -> list[bytes | None]:  # together
            return list(await asyncio.gather(*(store.get_async(k) for k in mapping)))
        try:
            got = [b or b"" for b in _sync.run(each())]
        except (OSError, RefkvError) as e:  # the read failed, or the policy refused it
            self._own_error = e
            raise
        except RuntimeError as e:  # called on refkv's own event loop, which this blocking read would stall
            raise RuntimeError("Parsed.bytes and seal's checksums block: call them from a thread, not from "
                               "refkv's event loop") from e
        out = []
        for src, offset, length in ranges:
            if not length:
                out.append(b"")
                continue
            k = next(k for k, (s2, a, b) in enumerate(runs) if s2 == src and a <= offset and offset + length <= b)
            start = offset - runs[k][1]
            out.append(got[k][start:start + length])
        return out

    @overload
    def bytes(self, item: int | tuple[int, int, int], /) -> bytes: ...
    @overload
    def bytes(self, item: int | tuple[int, int, int], other: int | tuple[int, int, int], /,
              *more: int | tuple[int, int, int]) -> list[bytes]: ...
    def bytes(self, *items: int | tuple[int, int, int]) -> bytes | list[bytes]:
        """The bytes of each item, an element (by index) or a range `(source, offset, length)` (a
        gap's, say): an element's own extent, from the IR where the parser kept them and otherwise
        read through the input's sources. An element in a derived space gives its bytes there (the
        inflated stream's) where the parser kept them, and a ValueError where it kept none or kept
        a decoded value of another length (`ir.value` gives that), since no range of a source holds
        them. Several items are read together. What is read from
        the sources counts against `max_bytes`; ValueError past it, and for an element with no
        bytes of its own (a node, a derived element); TypeError for a range that is not three ints,
        and KeyError for one of no source of the input, or of a negative offset or length."""
        if not items:
            raise TypeError("bytes() of nothing")
        out: list[bytes | None] = []
        wanted: list[tuple[int, int, int]] = []
        for item in items:
            if isinstance(item, tuple):
                if len(item) != 3 or not all(type(x) is int for x in item):
                    raise TypeError(f"a range is (source, offset, length), each an int, not {item!r}")
                wanted.append(item)
                out.append(None)
                continue
            i = self._element(item)
            raw = self._ir.raw(i)
            if raw is not None and self._ir.kind(i) != ALIAS and len(raw) == self._ir.extent(i)[1]:
                out.append(bytes(raw))  # the element's own bytes, as the parser kept them
                continue  # (bytes of another length are a decoded value, ir.value's, not the element's)
            ref = self.span(i)
            wanted.append((ref.source, ref.offset, ref.length))
            out.append(None)
        total = _fetched(wanted, (self.policy or Policy()).max_coalesce_gap)
        if self._read + total > self.max_bytes:
            raise ValueError(f"reading {total} more bytes (ranges as the reader merges them) would pass the input's "
                             f"max_bytes of {self.max_bytes}")
        got = iter(self._read_ranges(wanted))
        self._read += total
        done = [b if b is not None else next(got) for b in out]
        return done[0] if len(items) == 1 else done


def _drive(ref: str) -> bool:
    """Whether a URI reference is a Windows path's (`C:/...`), which is absolute."""
    return len(ref) > 1 and ref[1] == ":" and ref[0].isalpha()


def _runs(ranges: list[tuple[int, int, int]], gap: int = MERGE_GAP) -> list[tuple[int, int, int]]:
    """`ranges` of each source at most `gap` apart (the input's reader policy's coalescing gap)
    merged into runs `(source, start, end)`, overlapping and repeated ranges once, the bytes between
    them included: what is read."""
    by: dict[int, list[tuple[int, int]]] = {}
    for source, offset, length in ranges:
        if length > 0:
            by.setdefault(source, []).append((offset, offset + length))
    out = []
    for source, spans in sorted(by.items()):
        spans.sort()
        start, end = spans[0]
        for a, b in spans[1:]:
            if a > end + gap:
                out.append((source, start, end))
                start, end = a, b
            else:
                end = max(end, b)
        out.append((source, start, end))
    return out


def _fetched(ranges: list[tuple[int, int, int]], gap: int = MERGE_GAP) -> int:
    """The bytes reading `ranges` together reads (`_runs`)."""
    return sum(b - a for _, a, b in _runs(ranges, gap))


async def read_async(location: str | os.PathLike[str], url: str | None = None,
                     **opts: Unpack[ReadOptions]) -> Parsed:
    """The input at `location` read as `zarrify` reads it (the same sniffing, siblings, pins, reader
    policy and object stores), as a `Parsed`. `url`, `policy`, `registry`, `checksums`, `scope`,
    `chunking` and `limits` are `zarrify`'s: `scope` what a file input may read besides itself,
    `chunking` how refkv's convention cuts it (`Parsed.chunking`), and `limits` its budget's;
    `max_bytes` bounds what `Parsed.bytes` reads (default `MAX_BYTES`). The defaults are
    `refkv.pipeline.options.Options`'. Raises
    `Rejected` as `zarrify` does, and `NoIrError` (a ValueError) for an input whose run keeps no IR
    (a store of DICOM files). It may read an input that `zarrify` rejects, whose parser accepts it and
    which refkv's own output cannot hold: `project` then raises `Rejected`."""
    return await read_options_async(location, Options(url=url, **keywords("read_async", ReadOptions.__optional_keys__,
                                                                         opts)))


async def read_options_async(location: str | os.PathLike[str], options: Options) -> Parsed:
    """`read_async`, with its options as one."""
    location = os.fspath(location)
    resolver = Resolver(options.registry)
    # the built-in output, if asked for, is only built from: `seal` holds what is written to the limits
    parse = await stage.parse_async(location, dataclasses.replace(options, registry=resolver, described=True),
                                    written=False)
    if parse.formed is not None:
        raise NoIrError(f"{location}: its run keeps no IR, so refkv.build cannot read it")
    # a `file:` URL, read as its path
    return await parsed_async(parse, local_path(location, options.policy), options, resolver)


async def parsed_async(parse: stage.Parse, location: str, options: Options, resolver: Resolver) -> Parsed:
    """The `Parsed` of a parse (`refkv.pipeline.parse`) made of the input at `location` with `options`
    (its `registry` the one the call was given, read with `resolver`), which it closes with it: for
    `read`, and for `zarrify` with a plugin layout, which parses with its own options."""
    run = parse.parse
    url = options.url
    read_base = None
    try:
        if isinstance(run, StoreParse) and url is not None and is_store(location):
            # a store's objects lie under it, where `read` opened them; the output names them under `url`
            read_base = location if "://" in location else path_reference(os.path.abspath(location))  # noqa: PTH100, ASYNC240 (no I/O: the path made absolute)
            read_base = read_base if read_base.endswith("/") else read_base + "/"
        elif isinstance(run, StoreParse) and url is not None:
            # a file read as a store, its objects found beside it: read again as `read` opened them
            again = Options(profile=parse.fmt, policy=options.policy, registry=resolver, scope=options.scope,
                            chunking=run.chunking, limits=options.limits)
            local = await stage.parse_async(location, again)
            there = local.parse
            local.close()  # read for where its objects lie, and their sizes
            if not isinstance(there, StoreParse) or sorted(there.sizes.items()) != sorted(run.sizes.items()):
                raise ValueError(f"{location}: its objects, read at {location} and named under {url}, differ")  # noqa: TRY301
            read_base = there.url
        return Parsed(parse, location, options, resolver, read_base=read_base)
    except BaseException:
        parse.close()
        raise


async def read_source_async(archive: str | os.PathLike[str], **opts: Unpack[ReadOptions]) -> Parsed:
    """The source an archive refkv wrote was made from, read again as `read` reads it: for the
    metadata its convention does not present, which the archive does not hold but references the
    bytes of (spec/conventions.md §8
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>). `archive`
    is a vzip or phkv archive's path or URL (`refkv.open`'s). A file input is read where the
    archive's `refkv_source/file` references it, its URL resolved against the archive's as a reader
    resolves it; a store, or a file read as one, at the root's `source.url`, resolved so too. The
    `Parsed` names the URL the root gives when that is absolute. Raises `ResolutionError` when the
    file's size is not the one the root records (the file changed since the archive was made),
    `ValueError` for an archive
    whose root declares no refkv convention, and what `read` raises; `policy`, `registry`, `checksums`,
    `max_bytes`, `scope`, `chunking` and `limits` are `read`'s, and `policy` and `registry` open the archive
    too."""
    options = Options(**keywords("read_source_async", ReadOptions.__optional_keys__, opts))
    store = open_archive(os.fspath(archive), policy=options.policy or Policy(), registry=options.registry)
    root = await store.get_async("zarr.json")
    try:
        # the archive's root is refkv's own text, read as deep as it was written and with no limit
        # of a profile's documents (spec/zarrify.md §1.10
        # <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>)
        doc: Any = _json.loads(root if root is not None else b"null")
        prop = doc["attributes"][CONVENTION_KEY]
        given, size = prop["source"]["url"], prop["source"].get("size")
    except (TypeError, KeyError, ValueError):
        raise ValueError(f"{os.fspath(archive)}: its root declares no refkv convention") from None
    whole = await store.value_async(SOURCE_FILE)
    sources = store.sources
    if isinstance(whole, Range) and sources[whole.source].url is not None:
        where = resolve_reference(store.url, cast("str", sources[whole.source].url))
    else:
        where = resolve_reference(store.url, given)
    named = given if is_url(given) else None  # a relative URL names the file as read here
    parsed = await read_options_async(where, dataclasses.replace(options, url=named))
    if size is not None and parsed.sources[0].size != size:
        parsed.close()
        raise ResolutionError(f"{where} is {parsed.sources[0].size} bytes, not the {size} the archive's root records: "
                              "the file changed since the archive was made")
    return parsed


def read_source(archive: str | os.PathLike[str], **opts: Unpack[ReadOptions]) -> Parsed:
    """`read_source_async`, the caller's thread waiting for it."""
    keywords("read_source", ReadOptions.__optional_keys__, opts)
    return _sync.run(read_source_async(archive, **opts))


def read(location: str | os.PathLike[str], url: str | None = None, **opts: Unpack[ReadOptions]) -> Parsed:
    """`read_async`, the caller's thread waiting for it."""
    keywords("read", ReadOptions.__optional_keys__, opts)
    return _sync.run(read_async(location, url, **opts))
