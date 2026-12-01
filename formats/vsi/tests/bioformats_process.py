"""Bio-Formats (bioio-bioformats) in a process of its own, for the VSI tests that compare with it
(test_vsi.py, test_vsi_stored.py, test_vsi_description.py): one spawned process, whose JVM the
test process never starts.

A JVM in the test process breaks it: on x86-64 Linux, h5py's writes crash a process in which a JVM
runs; a JVM that had read every fixture left the test process to crash later, in tests of other
native libraries; the suite stalled at the first in-process start of Bio-Formats until CI's job
limit cancelled it; and on macOS the process exited by SIGBUS after printing its summary, as the
JVM shut down. Its process here runs each call under a watchdog: a call that runs past `TIMEOUT`
writes every thread's Python stack to the standard error (the test's captured output) and ends the
process, so the test fails, named, where it would have hung."""

import faulthandler
import multiprocessing
import os
import traceback
from collections.abc import Callable, Container
from concurrent.futures import ProcessPoolExecutor
from concurrent.futures.process import BrokenProcessPool
from functools import cache
from pathlib import Path
from typing import Any

import numpy as np
import paths

# a call's limit, in seconds: the first starts the JVM, which may fetch a JDK and Bio-Formats
TIMEOUT = 600


def watched[T](f: Callable[..., T], args: tuple, seconds: float) -> T:
    """`f(*args)`, in Bio-Formats' process; past `seconds`, the stacks, and the process ends. What
    it raises comes back as a RuntimeError of its traceback: a Java exception does not pickle, and
    sending one back (Bio-Formats' FormatException) ended the process, which broke the pool."""
    faulthandler.dump_traceback_later(seconds, exit=True)
    try:
        return f(*args)
    except Exception as e:  # noqa: BLE001 (any of it, Java's too: sent back as text)
        raise RuntimeError("".join(traceback.format_exception(e))) from None
    finally:
        faulthandler.cancel_dump_traceback_later()


def starts() -> bool:
    """Whether bioio-bioformats starts its JVM and opens a slide (it needs Java and Maven to fetch
    Bio-Formats), in Bio-Formats' process."""
    try:
        from bioio_bioformats import Reader  # noqa: PLC0415 (optional, and it starts a JVM: in this process only)

        Reader(str(paths.of("vsi").fixtures / "vsi_no_stacks.vsi"))
    except Exception:  # noqa: BLE001 - no JVM, no Maven, no network: not a failure of the profile
        return False
    return True


@cache
def pool() -> ProcessPoolExecutor | None:
    """The process Bio-Formats runs in, spawned; None where Bio-Formats does not start."""
    if os.environ.get("REFKV_NO_BIOFORMATS"):
        return None
    p = ProcessPoolExecutor(max_workers=1, mp_context=multiprocessing.get_context("spawn"))
    try:
        started = p.submit(watched, starts, (), TIMEOUT).result()
    except BrokenProcessPool:
        return p  # its watchdog ended it: every call fails, at once, and none waits for another
    if not started:
        p.shutdown()
        return None
    return p


def available() -> bool:
    return pool() is not None


def call[T](f: Callable[..., T], *args: Any) -> T:
    """`f(*args)` in Bio-Formats' process: `f` a module-level function, its arguments and result
    pickled. Once the process has ended (its watchdog's doing), every call raises BrokenProcessPool
    at once: a hang fails its tests, and does not wait out the watchdog again in each."""
    p = pool()
    assert p is not None, "Bio-Formats is not available"
    return p.submit(watched, f, args, TIMEOUT).result()


def scenes(path: str, crop: int | None = None, pixels: Container[int] | None = None) -> list[dict[str, Any]] | None:
    """What Bio-Formats reads of the slide at `path`, in its process: of each scene, in its order, its
    `name`, and, of the scenes whose indexes are in `pixels` (every scene by default), whether its pixels have samples
    (`rgb`), its `levels` (each level's number to its pixels, TCZYX, with S last if `rgb`; of a level
    over `crop` pixels, the 512 by 512 square at its center), its `channel_names` and its
    `pixel_sizes` (X, Y, Z) at level 0. None where Bio-Formats does not open the slide."""
    from bioio_bioformats import Reader  # noqa: PLC0415 (optional, and it starts a JVM: in this process only)

    try:
        r = Reader(path)
    except Exception:  # noqa: BLE001  (whatever Bio-Formats raises of a file it does not read)
        return None
    out: list[dict[str, Any]] = []
    for k, scene in enumerate(r.scenes or ()):
        if pixels is not None and k not in pixels:
            out.append({"name": str(scene)})
            continue
        r.set_scene(scene)
        r.set_resolution_level(0)  # the level stays set across scenes
        rgb = "S" in str(r.dims)
        order = "TCZYXS" if rgb else "TCZYX"
        levels: dict[int, np.ndarray] = {}
        for level in r.resolution_levels:
            r.set_resolution_level(level)
            h, w = r.dims.Y, r.dims.X
            if crop is not None and w * h > crop:
                ys, xs = slice(h // 2 - 256, h // 2 + 256), slice(w // 2 - 256, w // 2 + 256)
                levels[level] = np.asarray(r.get_image_dask_data(order)[:, :, :, ys, xs])
            else:
                levels[level] = r.get_image_data(order)
        names = r.channel_names
        r.set_resolution_level(0)
        px = r.physical_pixel_sizes
        out.append({"name": str(scene), "rgb": rgb, "levels": levels,
                    "channel_names": None if names is None else [str(n) for n in names],
                    "pixel_sizes": (px.X, px.Y, px.Z)})
    return out


def read(path: Path, crop: int | None = None, pixels: Container[int] | None = None) -> list[dict[str, Any]] | None:
    """`scenes` of the slide at `path`, read in Bio-Formats' process."""
    return call(scenes, str(path), crop, pixels)
