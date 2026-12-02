"""What one build of refkv makes of an input, for tools/compare_builds.py, which runs this file with
the Python of each of the two builds it compares. It calls refkv only through `refkv.build.read`,
`refkv.zarrify.zarrify` and the IR they give (`refkv.ir.Ir`, `refkv._core.Ir`), which both builds
must have.

It reads requests on stdin and answers each on stdout, a JSON line each. Its first line says where
refkv was imported from. A request is `{"input", "where", "url", "private", "variants"}`: the input's
name, the location it is read at, the URL it is named by (or null), whether private hosts are read,
and which of VARIANTS to write outputs with. The answer is the input's record, by part:

- `read`: the profile, or the exception's name and message;
- `unrecorded`: only where the IR of an input that was read could not be recorded, why: a fault of
  this file or of the build's API, which fails the run even where both builds have it;
- `elements`: each IR element by `<index> <path>`: its kind, type, space, extent, name index, run,
  target, the kind it had, and the digest of its held value's bytes;
- `shared`: the digest and length of each shared byte string;
- `forms`: each element's form by `<index> <path>`, parsed, a recipe's `["shared", k]` with the
  digest of the string in place of `k`, so that a renumbering is not a difference;
- `form_text`: the table of forms as text, and each element's form id, as the IR numbers them;
- `stored`: the stored arrays and the chains, as `stored_arrays()` gives them;
- `chunk_map`: the chunk map's rows, every column;
- `stored_array`: what `refkv.build.stored_array` gives for each described array (its codecs, its
  shapes and its chunks' values), or the text that refuses it;
- `description`: the description, its members in order;
- `output.<variant>`: the output written so: each document, each reference (a source by its URL, or
  by its data's digest), the sources, the keys' order, the placement and the summary; or the
  exception's name and message.
"""

from __future__ import annotations

import hashlib
import json
import os
import sys
from collections.abc import Callable
from typing import Any

import pyarrow as pa

import refkv
from refkv import ReferenceStore
from refkv._core import Chunking
from refkv.build import Parsed, read, stored_array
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


def digest(data: bytes) -> str:
    return f"{len(data)}:{hashlib.sha256(data).hexdigest()[:16]}"


def text(data: bytes) -> str:
    """A document's bytes, readable where they are UTF-8."""
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return digest(data)


def attempt(f: Callable[[], Any]) -> Any:
    """What `f` gives, or what it raises: its type's name and its message (a panic of the core's is
    a BaseException)."""
    try:
        return f()
    except (KeyboardInterrupt, SystemExit):
        raise
    except BaseException as e:  # noqa: BLE001 (whatever refuses the input is its result)
        return {"error": type(e).__name__, "message": str(e)}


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
        "summary": json.dumps({k: v for k, v in store.info.items() if k != "planner"}, ensure_ascii=False, default=str),
    }


def described(p: Parsed, array: int, item_bits: int | None) -> dict[str, Any]:
    bits = item_bits or 8
    a = stored_array(p, array, f"uint{bits}" if bits in (8, 16, 32, 64) else f"r{bits}")
    chunks = [f"{k}={v!r}" for k, v in sorted(a.chunks.items())]
    return {"shape": a.shape, "chunk_shape": a.chunk_shape, "codecs": a.codecs, "chunks": len(chunks),
            "values": digest("\n".join(chunks).encode())}


def of_ir(p: Parsed) -> dict[str, Any]:
    ir, core = p.ir, p.ir._core  # the bindings' IR, whose JSON and Arrow forms these are
    shared = [digest(bytes(s)) for s in ir.shared()]
    elements, forms = {}, {}
    for i in range(len(ir)):
        key = f"{i} {ir.path(i)}"
        raw = ir.raw(i)
        elements[key] = {"kind": ir.kind(i), "type": ir.type(i), "space": ir.space(i), "extent": ir.extent(i),
                         "nidx": core.nidx(i), "run": core.run(i), "target": ir.target(i), "was": core.was_kind(i),
                         "value": None if raw is None else digest(bytes(raw))}
        form = ir.form(i)
        if form is not None:
            forms[key] = json.loads(form)
            if isinstance(forms[key], dict):
                for step in forms[key].get("recipe") or []:
                    if step[0] == "shared":
                        step[1] = shared[int(step[1])]
    stored = json.loads(core.stored_arrays())
    return {
        "elements": elements, "shared": shared, "forms": forms,
        "form_text": {"forms": ir.forms(), "ids": core.form_ids()},
        "stored": stored,
        "chunk_map": pa.record_batch(ir.chunk_map()).to_pylist(),
        "stored_array": [attempt(lambda k=k, a=a: described(p, k, a["item_bits"]))
                         for k, a in enumerate(stored["arrays"])],
    }


def record(request: dict[str, Any]) -> dict[str, Any]:
    where, url = request["where"], request["url"]
    policy = Policy(allow_private_hosts=True) if request["private"] else None
    out: dict[str, Any] = {}

    def parsed() -> dict[str, Any]:
        with read(where, url=url, policy=policy) as p:
            out["description"] = json.dumps(p.description, ensure_ascii=False)
            ir = attempt(lambda: of_ir(p))
            out.update({"unrecorded": ir} if "error" in ir else ir)
            return {"profile": p.profile, "version": p.version}

    out["read"] = attempt(parsed)
    for name in request["variants"]:
        options = VARIANTS[name]
        out[f"output.{name}"] = attempt(lambda o=options: output(zarrify(where, url=url, policy=policy, **o)))
    return out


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
