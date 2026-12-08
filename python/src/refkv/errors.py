"""refkv's error classes, in a module that imports none of refkv's packages, so that each of them
(`refkv.ir`, `refkv.host`, `refkv.build`, `refkv.zarrify`) can raise and catch them.

The reader's errors are those of spec §6.4 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#64-errors>.
Each is a ValueError, and its `cls` is the class's name as the spec gives it and readers
report it (spec §6.5 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#65-error-reporting>):
"archive", "entry", "body", "payload", "resolution" or "request".

A zarrify call's are `Rejected`, the input is not accepted, `Failed`, the Rust core failed on
an input it accepted, and `NoIrError`, an input `refkv.build.read` has no IR of."""

import functools

from refkv._core import Failed

__all__ = ["ArchiveError", "BodyError", "BudgetExceeded", "EntryError", "Failed", "NoIrError", "PayloadError",
           "RefkvError", "Rejected", "RequestError", "ResolutionError"]


class RefkvError(ValueError):
    """The base of the six error classes; `cls` names the class."""

    cls = "error"


class ArchiveError(RefkvError):
    """The store cannot be opened: something opening checks (spec §6.1
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#61-opening>) failed."""

    cls = "archive"


class EntryError(RefkvError):
    """A key's kind cannot be told, or its record breaks a rule of the binding: classify, get and
    raw fail for that key alone."""

    cls = "entry"


class BodyError(RefkvError):
    """The bytes the store holds under a key cannot be read as the binding requires: get and raw
    of that key fail."""

    cls = "body"


class PayloadError(RefkvError):
    """A reference payload is malformed (spec §4.4
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#44-reference-payloads>): get fails for
    that key."""

    cls = "payload"


class ResolutionError(RefkvError):
    """A range of a reference cannot be resolved: its source, a pin that does not hold, or a URL
    the reader policy refuses (spec §6.7
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>)."""

    cls = "resolution"


class RequestError(RefkvError):
    """A request is invalid (`start > end`) or exceeds a resource limit of the reader, such as the
    reads or bytes one get may take: that operation fails."""

    cls = "request"


class Rejected(Exception):  # noqa: N818 (public name)
    """The input is not accepted by the profile (spec/zarrify.md §1.2
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>). `format`: the profile a store
    run that refused it read the store as (its store format, or the refinement chosen or named:
    `ome-zarr`), for a rejection by the run or by the output's checks; the store format the root keys
    chose (`zarr2`), for a refusal while choosing the store's profile; else None. `reads`: what the
    file's run that refused it had read, where one did, its `requests` and `bytes`
    (`refkv.host.runs.reads_of`), which a store form adds to its store's reads; else None."""

    def __init__(self, *args: object, format: str | None = None) -> None:  # noqa: A002 (the public keyword)
        super().__init__(*args)
        self.format = format
        self.reads: dict[str, int] | None = None


class BudgetExceeded(Rejected):
    """The input passes a limit of the run's budget (spec/zarrify.md §1.10
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): `limit` is its name, one
    of the limits refkv names, its own (`rows`, `objects`, ...) or a profile's (`<profile>.<name>`),
    and the input is read with that limit raised (`limits={limit: value}`). No limit changes how
    refkv describes an input within it."""

    def __init__(self, *args: object, limit: str, format: str | None = None) -> None:  # noqa: A002 (the public keyword)
        super().__init__(*args, format=format)
        self.limit = limit

    def __reduce__(self) -> tuple[object, ...]:
        """Pickled with its keywords, which `BaseException`'s own pickling (`cls(*args)`) leaves out:
        a worker's error reaches its caller with its `limit`."""
        return (functools.partial(type(self), limit=self.limit, format=self.format), self.args, self.__dict__)


def rejection(e: BaseException, format: str | None = None) -> Rejected:  # noqa: A002 (Rejected's keyword)
    """The core's rejection `e` (`refkv._core.Rejected`) as refkv's: a `BudgetExceeded` where it
    names a limit the caller may raise, else a `Rejected`; `format` as `Rejected.format`."""
    limit = getattr(e, "limit", None)
    if isinstance(limit, str):
        return BudgetExceeded(str(e), limit=limit, format=format)
    return Rejected(str(e), format=format)


class NoIrError(ValueError):
    """An input whose run keeps no IR, so that `refkv.build.read` has nothing to give: a store of
    DICOM files, which is joined from its files' outputs
    (formats/dicom/spec.md §9 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#9-the-store-form>)."""
