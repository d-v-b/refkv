"""What one build of refkv makes of an input, for tools/compare_builds.py, which runs this file with
the Python of each of the two builds it compares. It calls refkv only through `refkv.build.read`,
`refkv.zarrify.zarrify` and the IR they give (`refkv.ir.Ir`, `refkv._core.Ir`), which both builds
must have. What only a plugin's layout reads (a format's own view, `Parsed.reference`, `members` and
`gaps`, an element's decoded value) is in no part.

It reads requests on stdin and answers each on stdout, a JSON line each. Its first line says where
refkv was imported from. A request is `{"input", "where", "url", "private", "variants"}`: the input's
name, the location it is read at, the URL it is named by (or null), whether private hosts are read,
and which of VARIANTS to write outputs with. The answer is the input's record, by part:

- `read`: the profile, or the refusal (the exception's name and message);
- `sources`: the sources read, with their sizes, and a store's objects and where each starts;
- `elements`: each IR element by its path (`<path> #<n>` for the n-th of one path): its index, parent,
  kind, type, space, extent, name index, run, target, the kind it had, and the digest of its held
  value's bytes;
- `shared`: the digest and length of each shared byte string;
- `forms`: each element's form by its path, parsed, its members in no order, a recipe's
  `["shared", k]` with the digest of the string in place of `k`, so that a renumbering is no difference;
- `form_text`: the table of forms as text, and each element's form id, as the IR numbers them;
- `stored`: the stored arrays and the chains, as `stored_arrays()` gives them;
- `chunk_map`: the chunk map's Arrow schema, and its rows, every column;
- `stored_array`: what `refkv.build.stored_array` gives for each described array (its codecs, its
  shapes and its chunks' values), or its refusal;
- `description`: the description, as text, its members in order;
- `output.<variant>`: the output written so (VARIANTS): each document, each reference (a source by its
  URL, or by its data's digest), the sources, the keys' order, the placement and the summary; or the
  refusal;
- `faults`: only where a part raised what is no refusal (`refusal`): the part, the exception's name and
  its message. A fault may be this file's or the build's, so it fails a run even where both builds
  have it.
"""

from __future__ import annotations

import hashlib
import json
import os
import sys
from collections import Counter
from collections.abc import Callable
from typing import Any

import pyarrow as pa

import refkv
from refkv import ReferenceStore
from refkv._core import Chunking, Failed
from refkv.build import NoIrError, Parsed, read, stored_array
from refkv.errors import Rejected
from refkv.pb import Reference, parts
from refkv.policy import Policy
from refkv.zarrify import Dataset, Image, zarrify

# an output's options by name
VARIANTS: dict[str, dict[str, Any]] = {
    "plain": {},
    "checksums": {"checksums": True},
    # small files reach the copied edge chunk, and several chunks and shards (tests only, _core.pyi)
    "cut": {"chunking": Chunking(copy_threshold=64, chunk_frames=3, shard_frames=2)},
    "image": {"layouts": [Image()]},
    "dataset": {"layouts": [Image(), Dataset()]},
}

# the parts that refuse with a bare ValueError: `stored_array`, and a `layouts` the profile does not have
PLAIN_VALUE_ERRORS = ("stored_array", "output.dataset")


def refusal(part: str, e: BaseException) -> bool:
    """Whether `e` is the part's answer: the input is rejected, or its run keeps no IR; the core's failure
    of an output whose payload passes the limit, and no other, since `Failed` is the core's own bugs
    too; or a bare ValueError of PLAIN_VALUE_ERRORS. Recording the IR (`ir`) refuses nothing."""
    if part == "ir":
        return False
    if isinstance(e, Failed):
        return part.startswith("output.") and "a payload of up to " in str(e)
    return isinstance(e, (Rejected, NoIrError)) or (type(e) is ValueError and part in PLAIN_VALUE_ERRORS)


class Faults(list[tuple[str, str, str]]):
    """The faults of a record: (part, exception's name, message)."""

    def attempt(self, part: str, f: Callable[[], Any]) -> Any:
        """What `f` gives, or its refusal; None for a fault, which is kept (a panic of the core's is a
        BaseException)."""
        try:
            return f()
        except (KeyboardInterrupt, SystemExit):
            raise
        except BaseException as e:  # noqa: BLE001 (whatever it raises is recorded)
            if refusal(part, e):
                return {"error": type(e).__name__, "message": str(e)}
            self.append((part, type(e).__name__, str(e)))
            return None


def digest(data: bytes) -> str:
    return f"{len(data)}:{hashlib.sha256(data).hexdigest()[:16]}"


def text(data: bytes) -> str:
    """A document's bytes, readable where they are UTF-8."""
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return digest(data)


def output(store: ReferenceStore) -> dict[str, Any]:
    sources = [s.url if s.url is not None else f"data {digest(s.data or b'')}" for s in store.sources]

    def reference(value: Reference) -> list[Any]:
        return [[None if p.data is not None else sources[p.source], p.offset, p.length,
                 None if p.data is None else digest(p.data), p.crc32c] for p in parts(value)]

    return {
        "entries": {k: text(v) if isinstance(v, bytes) else reference(v) for k, v in store.mapping.items()},
        "sources": [[u, s.key, s.size, s.etag, s.modified_not_after]
                    for u, s in zip(sources, store.sources, strict=True)],
        "order": digest("\n".join(store.mapping).encode()),
        "open": sorted(store.read_at_open),
        "compressed": sorted(store.compressed),
        "page_size": store.page_size,
        "summary": json.dumps({k: v for k, v in store.info.items() if k != "planner"}, separators=(",", ":"),
                              ensure_ascii=False, default=str),
    }


def described(p: Parsed, array: int, item_bits: int | None) -> dict[str, Any]:
    bits = item_bits or 8
    a = stored_array(p, array, f"uint{bits}" if bits in (8, 16, 32, 64) else f"r{bits}")
    chunks = [f"{k}={v!r}" for k, v in sorted(a.chunks.items())]
    return {"shape": a.shape, "chunk_shape": a.chunk_shape, "codecs": a.codecs, "chunks": len(chunks),
            "values": digest("\n".join(chunks).encode())}


def of_ir(p: Parsed, faults: Faults) -> dict[str, Any]:
    ir, core = p.ir, p.ir._core  # the bindings' IR, whose JSON and Arrow forms these are
    shared = [digest(bytes(s)) for s in ir.shared()]
    elements, forms, seen = {}, {}, Counter[str]()
    for i in range(len(ir)):
        key = ir.path(i)
        seen[key] += 1
        if seen[key] > 1:
            key = f"{key} #{seen[key]}"
        raw = ir.raw(i)
        elements[key] = {"index": i, "parent": ir.parent(i), "kind": ir.kind(i), "type": ir.type(i),
                         "space": ir.space(i), "extent": ir.extent(i), "nidx": core.nidx(i), "run": core.run(i),
                         "target": ir.target(i), "was": core.was_kind(i),
                         "value": None if raw is None else digest(bytes(raw))}
        text_ = ir.form(i)
        if text_ is not None:
            form = json.loads(text_)
            for step in form.get("recipe") or []:
                if step[0] == "shared":
                    step[1] = shared[int(step[1])]
            forms[key] = json.loads(json.dumps(form, sort_keys=True))
    stored = json.loads(core.stored_arrays())
    chunk_map = pa.record_batch(ir.chunk_map())
    return {
        "sources": {"size": core.size, "objects": ir.object_bases(),
                    "read": [[s.url, s.key, s.size, s.etag] for s in p.sources]},
        "elements": elements, "shared": shared, "forms": forms,
        "form_text": {"forms": ir.forms(), "ids": core.form_ids()},
        "stored": stored,
        "chunk_map": {"schema": chunk_map.schema.to_string(truncate_metadata=False), "rows": chunk_map.to_pylist()},
        "stored_array": [faults.attempt("stored_array", lambda k=k, a=a: described(p, k, a["item_bits"]))
                         for k, a in enumerate(stored["arrays"])],
    }


def record(request: dict[str, Any]) -> dict[str, Any]:
    where, url = request["where"], request["url"]
    policy = Policy(allow_private_hosts=True) if request["private"] else None
    out: dict[str, Any] = {}
    faults = Faults()

    def parsed() -> dict[str, Any]:
        with read(where, url=url, policy=policy) as p:
            out["description"] = json.dumps(p.description, separators=(",", ":"), ensure_ascii=False)
            out.update(faults.attempt("ir", lambda: of_ir(p, faults)) or {})
            return {"profile": p.profile, "version": p.version}

    out["read"] = faults.attempt("read", parsed)
    for name in request["variants"]:
        part, options = f"output.{name}", VARIANTS[name]
        out[part] = faults.attempt(part, lambda o=options: output(zarrify(where, url=url, policy=policy, **o)))
    return {**out, "faults": faults} if faults else out


def main() -> int:
    answers = os.fdopen(os.dup(1), "w", encoding="utf-8")
    os.dup2(2, 1)  # what refkv or a library prints is no answer
    print(json.dumps({"refkv": refkv.__file__}), file=answers, flush=True)
    for line in sys.stdin:
        answer = json.dumps(record(json.loads(line)), ensure_ascii=True,
                            default=lambda v: bytes(v).hex() if isinstance(v, (bytes, memoryview)) else str(v))
        print(answer, file=answers, flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
