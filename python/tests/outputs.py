"""The built-in outputs and the runs of the Rust core the tests make (a plain module: test modules
import it, not conftest).

- `built_in(path)`: a file's built-in output, through the parse `refkv.zarrify` itself makes (the
  profile by the file's first bytes, or `fmt`), with its IR as `out.ir` (`ir_of(out)`).
- `file_run(fmt, transport)`: a file run alone, through the read planner: its IR, the parser's
  description and the planner's counts.
- `store_run(location)`: a store run alone, of the core's store format named (no profile chosen),
  over a store opened as the tests need (a fake S3 `opener`, a number of `workers`): its output,
  its IR and the run's counts.
"""

from __future__ import annotations

import asyncio
import json
from pathlib import Path

from refkv import _core, _sync
from refkv.errors import Rejected
from refkv.host import WORKERS, Opener, open_store
from refkv.host.beside import Scope
from refkv.host.planner import Transport, drive, new_run
from refkv.host.runs import parse_store_async
from refkv.ir.output import Output
from refkv.ir.store import StoreIrOutput
from refkv.pipeline.options import Options
from refkv.pipeline.parse import parse_async


def built_in(path: str | Path, url: str | None = None, *, fmt: str | None = None, checksums: bool = False,
             scope: Scope | None = None, chunking: _core.Chunking | None = None) -> tuple[str, Output]:
    """(profile, built-in output) of the file at `path`, named by `url` (default: the location
    read), read by the profile `fmt` when given, else by the one its first bytes give, and allowed
    to read the files `scope` names besides itself (`refkv.host.beside.scope_keys`). The output's
    `ir` is the IR it was projected from; with `checksums`, its ranges are to carry checksums, and
    its checksum function is set. The output of a store, or of a file read with the files beside it,
    is a `StoreIrOutput`, not an `Output`: a TypeError here (`refkv.zarrify._zarrify` gives it)."""
    async def run() -> tuple[str, Output | StoreIrOutput]:
        options = Options(url=url, profile=fmt, checksums=checksums, scope=scope, chunking=chunking)
        parsed = await parse_async(str(path), options)
        if parsed.formed is not None:
            raise TypeError(f"{parsed.formed.noun} has no built-in output with an IR")
        return parsed.fmt, await parsed.output_async()

    fmt, out = _sync.run(run())
    if not isinstance(out, Output):
        raise TypeError(f"{path}: a store's output, or a file's read with the files beside it, is a StoreIrOutput")
    return fmt, out


def ir_of(out: Output | StoreIrOutput) -> _core.Ir:
    """The IR `out` was projected from (`built_in` sets it)."""
    if out.ir is None:
        raise ValueError("an output made without its IR")
    return out.ir


def file_run(fmt: str, transport: Transport,
             conc: int | None = None) -> tuple[_core.Ir, dict[str, object], dict[str, object]]:
    """(IR, the parser's description, the planner's counts) of the file `transport` reads, run by
    the core's format `fmt` with at most `conc` requests at a time; Rejected as the core rejects
    it."""
    run = new_run(fmt, transport, conc)
    drive(run, transport, conc)
    try:
        ir, description, stats = run.finish()
    except _core.Rejected as e:
        raise Rejected(str(e)) from None
    return ir, json.loads(description), json.loads(stats)


def store_run(location: str, url: str | None = None, fmt: str = "zarr2", *, opener: Opener | None = None,
              workers: int | None = None,
              chunking: _core.Chunking | None = None) -> tuple[StoreIrOutput, _core.Ir, dict[str, object]]:
    """(output, IR, the run's counts) of the store at `location` (an http(s) store URL, listed and
    read through `opener` when given, or a local directory served at `url`), run by the core's
    store format `fmt` with at most `workers` reads at a time (default `refkv.host.WORKERS`)."""
    store = open_store(location, url, opener=opener, workers=WORKERS if workers is None else workers)

    async def run() -> tuple[StoreIrOutput, _core.Ir, dict[str, object]]:
        parsed = await parse_store_async(store, fmt, chunking=chunking)
        out = await asyncio.to_thread(parsed.output)
        return out, parsed.ir, parsed.stats

    try:
        return _sync.run(run())
    finally:
        store.close()
