"""The options a call reads an input with (`Options`), inputs named by their profile, and the layouts a
hierarchy holds (spec/zarrify.md §1.7
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#17-named-inputs-and-layouts>), as a call
names them (`refkv.zarrify` gives them).

`zarrify(location)` decides what `location` is: a store when it is a directory or a URL
ending in `/`, else a file whose first bytes (not its name) select its profile. A source or
store class names the profile instead, so the input is that format or is rejected with the
profile's own message, and holds the input's read options:

    from refkv.zarrify import zarrify, NdpiSource, Zarr2Store, MrcSource, Image

    zarrify(NdpiSource("https://example.org/slide"))      # an NDPI slide, or rejected
    zarrify(Zarr2Store("https://example.org/data.zarr"))  # a store, though its URL has no "/"
    zarrify(MrcSource("emd.map"), layouts=[Image()])      # the image, without the dataset

`Options` is every option a read or a zarrify takes, one value that the pipeline's stages are
given: `zarrify` and `refkv.build.read` build one of the keywords they are called with (each
function the ones it accepts, `ZarrifyOptions`, `StoreOptions` and `ReadOptions`), and a source or
store class gives one of its own (`Source.options()`, `Store.options()`). A layout's own options
(`layout=`, `layouts=`) are not in it.

`Source` and `Store` are the classes' bases. There is one class per profile of the registry
(formats/*/profile.json), in `refkv.pipeline.profile_classes`, which tools/profiles.py writes
from it (`just profiles`): `<Name>Source` for a file profile (`TiffSource`, `Mp4Source`,
`NdpiSource`, ...), `<Name>Store` for a store profile (`Zarr2Store`, `N5Store`, `OmeZarrStore`),
and both for a profile whose input is either (`SafeSource`, a `.SAFE.zip` file, and `SafeStore`, a
`.SAFE` directory). `Image` and `Dataset` are the layouts, and `layout_names` the names the Rust
core's projection takes for them.
"""

from __future__ import annotations

from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from typing import Any, ClassVar, TypedDict
from urllib.parse import urlsplit

from refkv._core import LIMITS, Chunking
from refkv._narrow import string
from refkv.host import WORKERS
from refkv.host.beside import Scope
from refkv.host.planner import limits_arg, url_scheme
from refkv.policy import Policy
from refkv.profiles import REGISTRY
from refkv.reader import Registry

__all__ = ["DATASET_LAYOUTS", "MAX_BYTES", "Dataset", "Image", "Options", "ReadOptions", "Source", "Store",
           "StoreOptions", "ZarrifyOptions", "keywords", "layout_names"]

MAX_BYTES = 64 << 20  # the default bound on what `refkv.build.Parsed.bytes` reads from sources


@dataclass(frozen=True)
class Options:
    """Every option a read or a zarrify takes (`refkv.zarrify.zarrify_async` and
    `refkv.build.read_async` say what each does), as the pipeline's stages are given them:

    - `url`: the URL the output names the input by (default: where it is read).
    - `profile`: the profile the input is read by, its first bytes or root keys untested (default:
      the one they select).
    - `checksums`: each range of a url source carries the CRC-32C of its bytes.
    - `policy`: the reader policy the input is read under (default `Policy()`).
    - `registry`: the application's object stores by URL prefix (a stage is given the
      `Resolver` its caller made of them, so that one is used throughout).
    - `connections`, `byte_cost`: a file's requests at a time, and the seconds the read planner
      charges a byte fetched beyond those asked (defaults: the planner's).
    - `scope`: what a file input may read besides itself (default: its directory).
    - `workers`: how many of a store's documents are read at a time.
    - `max_objects`: the most objects a store may list.
    - `store`: the input is a store, though its location does not say so (`zarrify_store`, a
      store class).
    - `chunking`: how refkv's convention cuts the source (default: the convention's).
    - `limits`: limits of the run's budget, by name, in place of their defaults (spec/zarrify.md
      §1.10 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#110-limits>): an input that
      passes one is `refkv.errors.BudgetExceeded`, naming it, and is read with it raised.
    - `max_bytes`: the most `refkv.build.Parsed.bytes` reads from sources.
    - `described`: the run describes the input's stored arrays in full, reading what only that
      description needs (`refkv._core.Run.describe`): set by the stages that make a
      `refkv.build.Parsed`, not an option of theirs."""

    url: str | None = None
    profile: str | None = None
    checksums: bool = False
    policy: Policy | None = field(default=None, compare=False)
    registry: Registry | None = field(default=None, compare=False)
    connections: int | None = None
    byte_cost: float | None = None
    scope: Scope | None = field(default=None, compare=False)
    workers: int = WORKERS
    max_objects: int | None = None
    store: bool = False
    chunking: Chunking | None = None
    limits: Mapping[str, int] | None = field(default=None, compare=False)
    max_bytes: int = MAX_BYTES
    described: bool = False

    def __post_init__(self) -> None:
        """`limits` checked before anything is read: ValueError for a name refkv has not, or a
        value that is not a whole number below 2^64."""
        given = limits_arg(self.limits) or {}
        if unknown := sorted(set(given) - set(LIMITS)):
            raise ValueError(f"no limit \"{unknown[0]}\": refkv's limits are {', '.join(LIMITS)}")
        if bad := sorted(k for k, v in given.items() if not 0 <= v < 1 << 64):
            raise ValueError(f"limits: {', '.join(bad)} not a whole number below 2^64")


class ZarrifyOptions(TypedDict, total=False):
    """The options `refkv.zarrify.zarrify` takes as keywords (None: the default)."""

    checksums: bool | None
    policy: Policy | None
    connections: int | None
    byte_cost: float | None
    workers: int | None
    scope: Scope | None
    registry: Registry | None
    chunking: Chunking | None
    limits: Mapping[str, int] | None


class StoreOptions(TypedDict, total=False):
    """The options `refkv.zarrify.zarrify_store` takes as keywords."""

    max_objects: int | None
    checksums: bool
    workers: int
    policy: Policy | None
    registry: Registry | None
    chunking: Chunking | None
    limits: Mapping[str, int] | None


class ReadOptions(TypedDict, total=False):
    """The options `refkv.build.read` and `refkv.build.read_source` take as keywords."""

    policy: Policy | None
    registry: Registry | None
    checksums: bool
    max_bytes: int
    scope: Scope | None
    chunking: Chunking | None
    limits: Mapping[str, int] | None


def keywords(call: str, accepted: frozenset[str], given: Mapping[str, object]) -> dict[str, Any]:
    """`given`, the keywords `call` was called with, each one of `accepted` (a `TypedDict`'s keys):
    else the `TypeError` Python raises for a keyword a function does not take."""
    for name in given:
        if name not in accepted:
            raise TypeError(f"{call}() got an unexpected keyword argument '{name}'")
    return dict(given)


@dataclass(frozen=True)
class Source:
    """A file to zarrify by the profile `profile`, without testing its first bytes: the
    profile's parser reads it, and rejects it with its own message if it is not its format.

    - `location`: a local path, an http(s) URL, or a URL under a prefix of `registry`.
    - `url`: the URL the archive names the source by (default: `location`).
    - `checksums`: each range of the file carries the CRC-32C of its bytes, which reads them.
    - `policy`: the reader policy the file is read under (default `Policy()`).
    - `connections`: requests at a time to a remote file (default 8).
    - `byte_cost`: the seconds of wall time the read planner charges a byte fetched beyond
      those asked (default 0.1 s per MB).
    - `scope`: what the file may read besides itself, a path or several (default: its directory;
      `zarrify` says more, spec/zarrify.md §1.9
      <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>).
    - `registry`: the application's object stores by URL prefix, which read the file under
      theirs (`zarrify_async`'s `registry`)."""

    profile: ClassVar[str] = ""  # the registry's name, set by each class
    location: str
    url: str | None = None
    checksums: bool = False
    policy: Policy | None = field(default=None, compare=False)
    connections: int | None = None
    byte_cost: float | None = None
    scope: Scope | None = field(default=None, compare=False)
    registry: Registry | None = field(default=None, compare=False)

    def options(self) -> Options:
        """The options the file is read with: its own, and its profile."""
        return Options(url=self.url, profile=self.profile, checksums=bool(self.checksums), policy=self.policy,
                       registry=self.registry, connections=self.connections, byte_cost=self.byte_cost,
                       scope=self.scope)


@dataclass(frozen=True)
class Store:
    """A store to zarrify by the profile `profile`, without testing its root's keys: the
    profile reads it, and rejects it with its own message if it is not its format.

    - `location`: a URL (http(s), or under a prefix of `registry`), a trailing `/` added if it
      has none, or a local directory, by its path or `file:` URL.
    - `url`: the store URL the archive names its objects by (for a local directory, its own
      `file:` URL by default).
    - `checksums`: each range carries the CRC-32C of its bytes, which reads them.
    - `policy`: the reader policy the store is listed and read under (default `Policy()`).
    - `workers`: how many of the store's documents are read at a time.
    - `max_objects`: the most objects the store may list.
    - `registry`: the application's object stores by URL prefix, which list and read the store
      under theirs (`zarrify_async`'s `registry`)."""

    profile: ClassVar[str] = ""
    location: str
    url: str | None = None
    checksums: bool = False
    policy: Policy | None = field(default=None, compare=False)
    workers: int = WORKERS
    max_objects: int | None = None
    registry: Registry | None = field(default=None, compare=False)

    @property
    def store_url(self) -> str:
        """`location`, as a store URL when it is a URL: its path ending in `/` (a query
        or fragment kept after it)."""
        if url_scheme(self.location) in (None, "file"):
            return self.location
        u = urlsplit(self.location)
        return u._replace(path=u.path if u.path.endswith("/") else u.path + "/").geturl()

    def options(self) -> Options:
        """The options the store is read with: its own, its profile, and that it is a store."""
        return Options(url=self.url, profile=self.profile, checksums=bool(self.checksums), policy=self.policy,
                       registry=self.registry, workers=self.workers, max_objects=self.max_objects, store=True)


@dataclass(frozen=True)
class Image:
    """The format's image layout: its convention's hierarchy, the root of every output."""


@dataclass(frozen=True)
class Dataset:
    """The format's dataset layout (conventions §9
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>), beside the
    image in the same hierarchy, referencing the same bytes: for a format with a dataset
    convention, `<format>-dataset` in the registry (MRC's, `mrc-dataset`)."""


# the profiles with a dataset layout: those whose `<name>-dataset` is a layout of the registry
DATASET_LAYOUTS = frozenset(string(e["name"]).removesuffix("-dataset") for e in REGISTRY if e["kind"] == "layout")


def layout_names(layouts: Iterable[object] | None, fmt: str) -> list[str] | None:
    """The layouts the projection of `fmt` writes beside the image, as the Rust core names
    them, for `layouts` (None: every one the format has)."""
    if layouts is None:
        return None
    layouts = list(layouts)
    if not any(isinstance(layout, Image) for layout in layouts):
        raise ValueError("layouts must hold Image(): the image layout is the hierarchy's root")
    for layout in layouts:
        if not isinstance(layout, (Image, Dataset)):
            raise TypeError(f"a layout is Image() or Dataset(), not {layout!r}")
    if any(isinstance(layout, Dataset) for layout in layouts):
        if fmt not in DATASET_LAYOUTS:
            have = ", ".join(sorted(DATASET_LAYOUTS)) or "none"
            raise ValueError(f"{fmt} has no dataset layout (the formats with one: {have})")
        return ["dataset"]
    return []
