"""Reference stores to and from Icechunk and kerchunk's Parquet references (experimental).

Both formats hold Zarr hierarchies, so they are here, beside refkv's other Zarr code, not in
refkv's core (`refkv.kerchunk` has kerchunk's JSON references, which assume no Zarr). Their
packages are not refkv's dependencies: each function imports its own and says which is missing.
What a format cannot hold of the Zarr hierarchy itself (a Zarr version, a codec, a data type),
that format's library refuses; refkv refuses only the values it cannot translate
(`refkv.translate.UntranslatableError`).

- `to_icechunk(store, session)`: the store's keys written into an Icechunk session, its references
  as virtual chunks, the bytes it holds as Icechunk's own; the session is not committed.
- `from_icechunk(session)`: a session's hierarchy as a store, its virtual chunks as references
  (with `drop={"etag", "modified_not_after"}`: Icechunk's API does not give their checksums).
- `to_kerchunk_parquet(store, path)`, `from_kerchunk_parquet(path)`: kerchunk's Parquet
  references, which hold Zarr v2 hierarchies only.
"""

from __future__ import annotations

import base64
import datetime as dt
import importlib
import itertools
import os
import shutil
import tempfile
from collections.abc import Iterable
from pathlib import Path
from types import ModuleType
from typing import TYPE_CHECKING, Any, Unpack

from refkv import _json, _sync
from refkv.kerchunk import Unresolved, parse_kerchunk_json, to_kerchunk_json
from refkv.pb import Range, Source
from refkv.refstore import ReferenceStore
from refkv.translate import Located, UntranslatableError, check_drop, copied, flatten, most_common_first

if TYPE_CHECKING:
    from refkv.refstore import ReferenceStoreOptions


def _needs(name: str, feature: str) -> ModuleType:
    try:
        return importlib.import_module(name)
    except ImportError as e:
        raise ImportError(f"{feature} needs {e.name or name!r}, which refkv does not install: "
                          f"pip install {name.split('.', 1)[0]}", name=e.name) from e


def _icechunk_store(session_or_store: object) -> Any:  # noqa: ANN401 (Icechunk's store, untyped here)
    return getattr(session_or_store, "store", session_or_store)


# ------------------------------------------------------------------------------- Icechunk


def to_icechunk(store: ReferenceStore, session: object, *, copy_below: int | None = None, drop: Iterable[str] = (),
                exclude: Iterable[str] = (), validate_containers: bool = True) -> None:
    """`to_icechunk_async`, run to its end."""
    _sync.run(to_icechunk_async(store, session, copy_below=copy_below, drop=drop, exclude=exclude,
                                validate_containers=validate_containers))


async def to_icechunk_async(
    store: ReferenceStore,
    session: object,
    *,
    copy_below: int | None = None,
    drop: Iterable[str] = (),
    exclude: Iterable[str] = (),
    validate_containers: bool = True,
) -> None:
    """Writes `store`'s keys into the Icechunk `session` (or its store), which the caller commits:
    each metadata document first, then each reference as a virtual chunk and each value the store
    holds as bytes, which Icechunk keeps as its own chunk.

    - `copy_below`: as for `refkv.kerchunk.to_kerchunk_json`.
    - `drop`: pins and checksums to leave out. A virtual chunk keeps one checksum, an ETag or a
      last modification time: a reference pinned with both needs one of them dropped, and a `size`
      pin or a CRC-32C, which Icechunk has no form for, needs dropping too.
    - `exclude`: prefixes of keys to leave out. Icechunk holds a reference only as an array's
      chunk, so a zarrified store's `refkv_source/` (references to the source's bytes) needs
      `exclude=("refkv_source/",)`, or Icechunk refuses it.
    - `validate_containers`: Icechunk's own check that each URL is under a virtual chunk container
      the repository declares.

    Raises `refkv.translate.UntranslatableError` listing every value with no Icechunk form, before
    writing anything; Icechunk and zarr raise their own errors for what they refuse, which may
    leave the session written in part (discard it).
    """
    _needs("icechunk", "to_icechunk")
    from zarr.core.buffer import default_buffer_prototype  # noqa: PLC0415 (zarr is the module's own)

    dropped = check_drop(drop)
    flat, problems = flatten(store, exclude)
    virtual: dict[str, tuple[Located, str | dt.datetime | None]] = {}
    held: dict[str, bytes] = {}
    for key, v in flat.items():
        if isinstance(v, bytes):
            if copied(key, v, copy_below, problems):
                held[key] = v
            continue
        checks = v.checks()
        kept = [p for p in ("etag", "modified_not_after") if p in checks and p not in dropped]
        if len(kept) > 1:
            problems[key] = ("an ETag pin and a last-modification pin, of which Icechunk keeps one "
                             "(drop one of etag, modified_not_after)")
        elif lost := checks - set(kept) - dropped:
            problems[key] = f"{', '.join(sorted(lost))} with no Icechunk form (drop={sorted(lost)} leaves them out)"
        else:
            checksum: str | dt.datetime | None = None
            if kept == ["etag"]:
                checksum = v.source.etag
            elif kept == ["modified_not_after"] and v.source.modified_not_after is not None:
                checksum = dt.datetime.fromtimestamp(v.source.modified_not_after, tz=dt.UTC)
            virtual[key] = (v, checksum)
    if problems:
        raise UntranslatableError("Icechunk", problems)
    ice = _icechunk_store(session)
    proto = default_buffer_prototype()
    documents = sorted((k for k in held if k.rsplit("/", 1)[-1] == "zarr.json"), key=lambda k: k.count("/"))
    for key in documents:  # an array's chunks need its metadata first
        await ice.set(key, proto.buffer.from_bytes(held.pop(key)))
    for key, data in held.items():
        await ice.set(key, proto.buffer.from_bytes(data))
    for key, (v, checksum) in virtual.items():
        ice.set_virtual_ref(key, v.url, offset=v.offset, length=v.length, checksum=checksum,
                            validate_container=validate_containers)


def from_icechunk(session: object, *, copy_below: int | None = None, drop: Iterable[str] = (),
                  **kwargs: Unpack[ReferenceStoreOptions]) -> ReferenceStore:
    """`from_icechunk_async`, run to its end."""
    return _sync.run(from_icechunk_async(session, copy_below=copy_below, drop=drop, **kwargs))


_UNREADABLE = frozenset({"etag", "modified_not_after"})
"""The checks a virtual chunk may carry in Icechunk that its Python API does not give."""


async def from_icechunk_async(session: object, *, copy_below: int | None = None, drop: Iterable[str] = (),
                              **kwargs: Unpack[ReferenceStoreOptions]) -> ReferenceStore:
    """The store of the hierarchy in the Icechunk `session` (or its store): its metadata
    documents and its inline and native chunks as bytes (copied: an Icechunk chunk is at no URL
    a reference may name, and `copy_below` refuses to refer to one), and each virtual chunk as a
    reference to its URL.

    Icechunk's Python API does not give a virtual chunk's checksum (its ETag or last modification
    time), so a reference made from one would carry no pin even where the repository checks the
    chunk: an array of virtual chunks is `UntranslatableError` unless the caller drops both checks
    (`drop={"etag", "modified_not_after"}`), even where its chunks have no checksum, since the API
    does not say which do. A hierarchy of no virtual chunks needs no `drop`."""
    _needs("icechunk", "from_icechunk")
    from zarr.core.buffer import default_buffer_prototype  # noqa: PLC0415 (zarr is the module's own)

    kept = _UNREADABLE - check_drop(drop)

    ice = _icechunk_store(session)
    proto = default_buffer_prototype()
    keys = [k async for k in ice.list()]
    documents = [k for k in keys if k.rsplit("/", 1)[-1] == "zarr.json"]
    docs: dict[str, bytes] = {k: (await ice.get(k, proto)).to_bytes() for k in documents}
    mapping: dict[str, bytes | tuple[str, int, int]] = dict(docs)
    problems: dict[str, str] = {}
    for doc in documents:
        meta = _json.loads(docs[doc])
        if meta.get("node_type") != "array":
            continue
        path = doc[: -len("zarr.json")].rstrip("/")
        try:
            name, sep = _chunk_key_encoding(meta)
        except ValueError as e:
            problems[doc] = str(e)
            continue
        async for coords, kinds, paths, offsets, lengths, inlined in ice.array_chunk_iterator(path or "/"):
            if kept and (doc in problems or (kinds == 2).any()):  # one problem for the array; nothing read
                problems[doc] = (f"an array of virtual chunks, whose checksums Icechunk's API does not give "
                                 f"(drop={sorted(_UNREADABLE)} leaves them out)")
                continue
            for i in range(len(kinds)):
                parts = [str(int(c)) for c in coords[i]]
                # zarr's own keys: "c" alone for a 0-d array's chunk, and "0" in the v2 encoding
                rest = sep.join(["c", *parts]) if name == "default" else (sep.join(parts) or "0")
                key = f"{path}/{rest}" if path else rest
                kind = int(kinds[i])
                if kind == 2:
                    mapping[key] = (paths[i], int(offsets[i]), int(lengths[i]))
                elif kind == 3:
                    if copied(key, data := bytes(inlined[i]), copy_below, problems):
                        mapping[key] = data
                else:
                    data = (await ice.get(key, proto)).to_bytes()
                    if copied(key, data, copy_below, problems):
                        mapping[key] = data
    if problems:
        raise UntranslatableError("refkv", problems)
    urls = most_common_first(v[0] for v in mapping.values() if isinstance(v, tuple))
    index = {u: i for i, u in enumerate(urls)}
    values = {k: (v if isinstance(v, bytes) else Range(index[v[0]], v[1], v[2])) for k, v in mapping.items()}
    return ReferenceStore(values, [Source(url=u) for u in urls], **kwargs)


def _chunk_key_encoding(meta: dict[str, Any]) -> tuple[str, str]:
    given = meta.get("chunk_key_encoding") or {"name": "default"}
    if not isinstance(given, (str, dict)):
        raise ValueError(f"an array whose chunk_key_encoding is {given!r}")  # noqa: TRY004 - a bad document
    enc: dict[str, Any] = {"name": given} if isinstance(given, str) else given
    name = enc.get("name", "default")
    if not isinstance(enc.get("configuration", {}), dict):
        raise ValueError(f"an array whose chunk_key_encoding is {given!r}")  # noqa: TRY004 - a bad document
    if name not in ("default", "v2"):
        raise ValueError(f"an array of the chunk key encoding {name!r}, whose keys refkv does not write yet")
    sep = enc.get("configuration", {}).get("separator", "/" if name == "default" else ".")
    return name, sep


# ------------------------------------------------------------------------ kerchunk Parquet


def to_kerchunk_parquet(store: ReferenceStore, path: str | os.PathLike[str], *, record_size: int = 100_000,
                        copy_below: int | None = None, drop: Iterable[str] = (),
                        exclude: Iterable[str] = ()) -> None:
    """Writes `store` as kerchunk's Parquet references at `path`, a directory that must not exist:
    its references as `to_kerchunk_json` gives them, which kerchunk lays out by each array's Zarr
    v2 metadata (`.zarray`), so a store of a Zarr v3 hierarchy is kerchunk's error. The directory
    appears only once every file is written.

    Parquet holds less than kerchunk's JSON, so these are `UntranslatableError` too: a key that is
    neither a metadata document nor a chunk inside its array's grid (kerchunk would put it in another
    chunk's row, or drop it), and a key `.zmetadata`, the name of Parquet's own index. A reference
    of no bytes at offset 0, which Parquet reads back as the whole object, is written as no bytes.
    Parquet names a directory by each array's path, so a key with an empty, `.` or `..` segment is
    refused, and the references written are read back before the directory appears: a value read
    back as another (two arrays whose paths one file system takes for one directory, such as `U` and
    `u` where case is ignored, or one name in two Unicode normalizations on macOS) is an error too.
    An array named `.zmetadata` in any case is refused wherever written, as the index's own file
    would be its directory where case is ignored. Metadata documents are held parsed, so they read
    back as equivalent JSON, written anew."""
    _needs("kerchunk", "to_kerchunk_parquet")
    from kerchunk.df import refs_to_dataframe  # noqa: PLC0415 (kerchunk is not refkv's dependency)

    target = Path(path)
    _check_braces(target)
    if target.exists():
        raise FileExistsError(f"{target}: kerchunk Parquet references are written to a new directory")
    refs = to_kerchunk_json(store, copy_below=copy_below, drop=drop, exclude=exclude)
    if problems := _parquet_problems(refs["refs"]):
        raise UntranslatableError("kerchunk Parquet", problems)
    refs["refs"] = {k: ("" if isinstance(v, list) and v[1:] == [0, 0] else v) for k, v in refs["refs"].items()}
    with tempfile.TemporaryDirectory(dir=target.parent, prefix=f".{target.name}.") as tmp:
        out = Path(tmp) / "refs"
        refs_to_dataframe(refs, str(out), record_size=record_size)
        if problems := _read_back_problems(refs["refs"], out):
            raise UntranslatableError("kerchunk Parquet", problems)
        shutil.move(str(out), str(target))


_V2_DOCUMENTS = (".zarray", ".zattrs", ".zgroup")


def _check_braces(path: Path) -> None:
    if "{" in str(path) or "}" in str(path):  # fsspec fills its record files' path in as a template
        raise ValueError(f"{path}: kerchunk Parquet references at a path with `{{` or `}}`, which fsspec misreads")


def _parquet_problems(refs: dict[str, Any]) -> dict[str, str]:
    """The keys of kerchunk references that kerchunk's Parquet layout would not hold as they are."""
    arrays: dict[str, dict[str, Any]] = {}
    for k, v in refs.items():
        if k.rsplit("/", 1)[-1] == ".zarray" and isinstance(v, str) and _is_json_object(v):
            arrays[k[: -len(".zarray")].rstrip("/")] = _json.loads(v)
    problems: dict[str, str] = {}
    for k, v in refs.items():
        parent, _, last = k.rpartition("/")
        if any(seg in ("", ".", "..") for seg in k.split("/")):
            problems[k] = "a key with an empty, `.` or `..` segment, which kerchunk Parquet would write elsewhere"
        elif k.split("/", 1)[0].casefold() == ".zmetadata":
            problems[k] = "the name of kerchunk Parquet's own index"
        elif last in _V2_DOCUMENTS:
            if not (isinstance(v, str) and not v.startswith("base64:") and _is_json_object(v)):
                problems[k] = "a metadata document that is not JSON text, which kerchunk Parquet holds only parsed"
        elif k.startswith(".z") or "/.z" in k:
            problems[k] = "a name kerchunk Parquet reads as a metadata document"
        elif isinstance(v, str) and v.startswith("base64:") and base64.b64decode(v[7:]).startswith(b"base64:"):
            problems[k] = "bytes that begin `base64:`, which fsspec decodes again when read from kerchunk Parquet"
        elif parent == "" and "" in arrays:
            problems[k] = "a chunk of a root array, which kerchunk Parquet does not hold"
        elif parent not in arrays:
            problems[k] = "a key of no array's chunks, which kerchunk Parquet does not hold"
        elif (why := _off_grid(last, arrays[parent])) is not None:
            problems[k] = why
    return problems


def _read_back_problems(refs: dict[str, Any], out: Path) -> dict[str, str]:
    """The keys whose values the Parquet references at `out` do not read back as `refs` gives them:
    the file system's word on which array paths share a directory."""
    wrote = parse_kerchunk_json({"version": 1, "refs": refs}).values
    back = from_kerchunk_parquet(out).values
    problems: dict[str, str] = {}
    for k in wrote.keys() | back.keys():
        a, b = wrote.get(k), back.get(k)
        if k.rsplit("/", 1)[-1] in _V2_DOCUMENTS and isinstance(a, bytes) and isinstance(b, bytes):
            equal = _json.equal(_json.loads(a), _json.loads(b))  # held parsed, and written anew
        else:
            equal = a == b
        if not equal:
            problems[k] = ("a value kerchunk Parquet reads back as another (its array's directory is another's "
                           "on this file system)" if a is not None else "a key kerchunk Parquet reads back but "
                           "the store does not have (its array's directory is another's on this file system)")
    return problems


def _is_json_object(text: str) -> bool:
    try:
        return isinstance(_json.loads(text), dict)
    except ValueError:
        return False


def _off_grid(name: str, meta: dict[str, Any]) -> str | None:
    """Why `name` is not the key of a chunk in the grid of the v2 array `meta`, or None."""
    if meta.get("dimension_separator", ".") != ".":
        return "a chunk of an array whose dimension_separator kerchunk Parquet does not read"
    shape, chunks = meta.get("shape", []), meta.get("chunks", [])
    grid = [-(-int(n) // max(int(c), 1)) for n, c in zip(shape, chunks, strict=False)]
    parts = name.split(".")
    if not grid:
        return None if name == "0" else "not the key of a 0-d array's one chunk (0)"
    # a row number names each chunk, so a name other than a row's own ("01") reads back as another
    if len(parts) != len(grid) or not all(p.isascii() and p.isdecimal() and p == str(int(p)) for p in parts):
        return f"not the key of a chunk in the array's grid {grid}"
    if any(int(p) >= g for p, g in zip(parts, grid, strict=True)):
        return f"a chunk outside the array's grid {grid}"
    return None


def from_kerchunk_parquet(path: str | os.PathLike[str], *, url: str | None = None) -> Unresolved:
    """kerchunk's Parquet references at `path`, unresolved as `refkv.kerchunk.parse_kerchunk_json`
    gives them: `.store()` builds the store, `.resolve()` first learns the sizes of objects
    referenced whole."""
    _needs("fsspec", "from_kerchunk_parquet")
    from fsspec.implementations.reference import LazyReferenceMapper  # noqa: PLC0415 (not refkv's dependency)

    _check_braces(Path(path))
    mapper = LazyReferenceMapper(str(path))
    # the metadata documents, from Parquet's own index (`.zmetadata`, not a key), and each array's
    # chunks by their place in its grid (fsspec's listing fails on a nested group); a row with no
    # reference and no bytes is a chunk not written
    refs: dict[str, Any] = {k: _json.dumps(doc).encode("utf-8") for k, doc in mapper.zmetadata.items()}
    for k, doc in mapper.zmetadata.items():
        if k.rsplit("/", 1)[-1] != ".zarray" or "/" not in k:
            continue
        field = k.rsplit("/", 1)[0]
        grid = [-(-int(n) // max(int(c), 1)) for n, c in zip(doc["shape"], doc["chunks"], strict=False)]
        written: dict[int, bool] = {}  # by record: a file holds each `record_size` chunks, in C order
        for i, place in enumerate(itertools.product(*(range(g) for g in grid))):
            record = i // mapper.record_size
            if record not in written:
                written[record] = mapper.fs.exists(mapper.url.format(field=field, record=record))
            if not written[record]:  # no chunk of the record was written
                continue
            key = f"{field}/{'.'.join(map(str, place)) or '0'}"
            try:
                v = mapper[key]
            except KeyError:
                continue
            if isinstance(v, bytes) and v.startswith(b"base64:"):  # as fsspec reads held bytes
                v = base64.b64decode(v[7:])
            if not (isinstance(v, list) and not isinstance(v[0], str)):
                refs[key] = v
    return parse_kerchunk_json({"version": 1, "refs": refs}, url=url)


__all__ = ["UntranslatableError", "from_icechunk", "from_icechunk_async", "from_kerchunk_parquet", "to_icechunk",
           "to_icechunk_async", "to_kerchunk_parquet"]
