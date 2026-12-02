"""What one build of refkv makes of each of a list of inputs, for tools/compare_builds.py, which runs
this file with the Python of each build.

    python build_dump.py INPUTS.json OUT.jsonl k n     # every n-th input from the k-th, from 0

INPUTS.json is a list of `[name, location, url or null]`. OUT.jsonl gets a line for each input, in
order: `[name, dump]`. A dump is complete, or it says that the input is rejected; **any other exception
ends the process**, so an input it cannot dump is an input with no line.

A dump is `{section: {key: {member: value}}}`:

- `read`: the profile and its version, or why the input is `rejected`, or has `no_ir` (a store form's
  run keeps none; its outputs are dumped all the same). An input rejected here has no other section;
- `sources`, `description` (a member for each of its own), `elements` and `forms` by the element's path
  (a recipe's `["shared", k]` with the string's digest in place of `k`), `form_text` (the same forms as
  the IR writes them), `shared`, `chains`, `stored` (the stored arrays), `chunk_map` (its schema, and
  its rows);
- `stored_array`: what `refkv.build.stored_array` gives for each array described, or why it refuses;
- `plain`, `cut` and `dataset`: the output written by default, cut small (so that small files reach the
  copied edge chunk, several chunks and several shards), and with the dataset layout where the
  profile has one: each document as text, each reference, and the output's own facts; or why it is
  `rejected`.

What only a plugin's layout reads is in none (a format's own view, `Parsed.reference`, an element's
decoded value), nor are an output's checksums, which `just outputs-check` covers.
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path
from typing import Any

import pyarrow as pa

import refkv
from refkv import ReferenceStore
from refkv._core import Chunking
from refkv.build import NoIrError, Parsed, read, stored_array
from refkv.errors import Rejected
from refkv.pb import Reference, parts
from refkv.profiles import PROFILES
from refkv.zarrify import Dataset, Image, zarrify

type Section = dict[str, dict[str, Any]]

CUT = Chunking(copy_threshold=64, chunk_frames=3, shard_frames=2)


def digest(data: bytes) -> str:
    return f"{len(data)}:{hashlib.sha256(data).hexdigest()[:16]}"


def output(**options: Any) -> Section:
    """An output: a key for each entry, and the key `""` for the output itself."""
    try:
        store: ReferenceStore = zarrify(**options)
    except Rejected as e:
        return {"": {"rejected": str(e)}}
    sources = [s.url if s.url is not None else f"data {digest(s.data or b'')}" for s in store.sources]

    def reference(value: Reference) -> list[Any]:
        return [[sources[p.source], p.offset, p.length] if p.data is None else digest(p.data) for p in parts(value)]

    out: Section = {k: {"document": v.decode("utf-8", "backslashreplace")} if isinstance(v, bytes)
                    else {"reference": reference(v)} for k, v in store.mapping.items()}
    out[""] = {"sources": [[u, s.key, s.size, s.etag, s.modified_not_after]
                           for u, s in zip(sources, store.sources, strict=True)],
               "order": list(store.mapping), "open": sorted(store.read_at_open),
               "compressed": sorted(store.compressed), "page_size": store.page_size,
               "summary": {k: v for k, v in store.info.items() if k != "planner"}}
    return out


def array(p: Parsed, k: int, item_bits: int | None) -> dict[str, Any]:
    """What `stored_array` gives for an array, of a data type of its elements' size."""
    bits = item_bits or 8
    try:
        a = stored_array(p, k, f"uint{bits}" if bits in (8, 16, 32, 64) else f"r{bits}")
    except ValueError as e:
        if type(e) is not ValueError:  # not its refusal
            raise
        return {"refused": str(e)}
    return {"shape": a.shape, "chunk_shape": a.chunk_shape, "codecs": a.codecs,
            "chunks": {str(c): repr(v) for c, v in sorted(a.chunks.items())}}


def ir(p: Parsed) -> dict[str, Section]:
    ir, core = p.ir, p.ir._core  # the bindings' IR, whose JSON and Arrow forms these are
    shared = [digest(bytes(s)) for s in ir.shared()]
    elements: Section = {}
    forms: Section = {}
    texts: Section = {}
    for i in range(len(ir)):
        path, raw, text = ir.path(i), ir.raw(i), ir.form(i)
        if path in elements:
            raise AssertionError(f"two elements at {path!r}")
        elements[path] = {"index": i, "parent": ir.parent(i), "kind": ir.kind(i), "type": ir.type(i),
                          "space": ir.space(i), "extent": ir.extent(i), "nidx": core.nidx(i), "run": core.run(i),
                          "target": ir.target(i), "was": core.was_kind(i),
                          "value": None if raw is None else digest(bytes(raw))}
        if text is not None:
            texts[path] = {"text": text}
            forms[path] = json.loads(text)
            for step in forms[path].get("recipe") or []:
                if step[0] == "shared":
                    step[1] = shared[int(step[1])]
    stored = json.loads(core.stored_arrays())
    rows = pa.record_batch(ir.chunk_map())
    return {
        "sources": {"": {"size": core.size, "objects": ir.object_bases(),
                         "read": [[s.url, s.key, s.size, s.etag] for s in p.sources]}},
        "description": {"": p.description},
        "elements": elements, "forms": forms, "form_text": texts,
        "shared": {str(k): {"bytes": s} for k, s in enumerate(shared)},
        "chains": {str(k): {"codecs": c} for k, c in enumerate(stored["chains"])},
        "stored": {**{str(k): a for k, a in enumerate(stored["arrays"])}, "": {"undescribed": stored["undescribed"]}},
        "chunk_map": {**{str(k): r for k, r in enumerate(rows.to_pylist())},
                      "": {"schema": rows.schema.to_string(truncate_metadata=False)}},
        "stored_array": {str(k): array(p, k, a["item_bits"]) for k, a in enumerate(stored["arrays"])},
    }


def dump(where: str, url: str | None) -> dict[str, Section]:
    """An input's dump: complete, or its rejection."""
    out: dict[str, Section] = {}
    profile = None
    try:
        with read(where, url=url) as p:
            profile = p.profile
            out = {"read": {"": {"profile": profile, "version": p.version}}, **ir(p)}
    except Rejected as e:
        return {"read": {"": {"rejected": str(e)}}}
    except NoIrError as e:
        out = {"read": {"": {"no_ir": str(e)}}}
    out["plain"] = output(location=where, url=url)
    out["cut"] = output(location=where, url=url, chunking=CUT)
    if f"{profile}-dataset" in PROFILES:
        out["dataset"] = output(location=where, url=url, layouts=[Image(), Dataset()])
    return out


def main(argv: list[str]) -> int:
    inputs, out, k, n = json.loads(Path(argv[0]).read_text()), Path(argv[1]), int(argv[2]), int(argv[3])
    print(refkv.__file__, flush=True)
    with out.open("w", encoding="utf-8") as f:
        for name, where, url in inputs[k::n]:
            try:
                line = json.dumps([name, dump(where, url)], default=lambda v: bytes(v).hex())
            except BaseException:
                print(f"no dump of {name}", file=sys.stderr, flush=True)
                raise
            f.write(line + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
