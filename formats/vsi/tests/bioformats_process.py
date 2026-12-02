"""Bio-Formats (bioio-bioformats) in a process of its own, for the VSI tests that compare with it
(test_vsi.py, test_vsi_stored.py, test_vsi_description.py): one spawned process, whose JVM the
test process never starts.

A JVM in the test process breaks it: on x86-64 Linux, h5py's writes crash a process in which a JVM
runs; a JVM that had read every fixture left the test process to crash later, in tests of other
native libraries; the suite stalled at the first in-process start of Bio-Formats until CI's job
limit cancelled it; and on macOS the process exited by SIGBUS after printing its summary, as the
JVM shut down.

Bio-Formats is fetched before any call (bioformats_fetch.py): where its servers do not give it, the
tests that need it skip, and say why. Anything else that goes wrong is a failure. The process runs
each call under a watchdog: a call that runs past `TIMEOUT` writes every thread's Python stack to the
standard error (the test's captured output) and ends the process, so the test fails, named, where it
would have hung. A process that ended fails the test whose call it was in, and the next call starts
another, until `ENDINGS` have: then every call fails at once."""

import faulthandler
import importlib.util
import multiprocessing
import os
import shutil
import subprocess
import traceback
from collections.abc import Callable, Container
from concurrent.futures import ProcessPoolExecutor
from concurrent.futures.process import BrokenProcessPool
from functools import cache
from pathlib import Path
from typing import Any

import bioformats_fetch
import numpy as np

# a call's limit, in seconds: the first starts the JVM
TIMEOUT = 180
# how many of its processes may end before every call fails: a call that always hangs would otherwise
# take TIMEOUT in each test, past CI's limit, which leaves no log
ENDINGS = 2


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


def has_java() -> bool:
    """Whether the Java the process would take runs: JAVA_HOME's, which JPype takes first, or PATH's (macOS
    has one there that only says there is no Java)."""
    home = os.environ.get("JAVA_HOME")
    java = shutil.which("java", path=str(Path(home) / "bin")) if home else shutil.which("java")
    if java is None:
        return False
    try:
        return subprocess.run([java, "-version"], capture_output=True, check=False, timeout=60).returncode == 0
    except OSError:  # a file that does not run
        return False


@cache
def unavailable() -> str | None:
    """Why the tests do not compare with Bio-Formats here, or None where they do: it is fetched."""
    if os.environ.get("REFKV_NO_BIOFORMATS"):
        return "REFKV_NO_BIOFORMATS is set"
    for package in ("bioio_bioformats", "jpype"):  # CI's free-threaded job has no JPype
        if importlib.util.find_spec(package) is None:
            return f"{package} is not installed"
    if not has_java():
        if os.environ.get("CI"):
            raise RuntimeError("no Java: pixi's environment, which CI runs in, has it")
        return "no Java: run in pixi's environment (README.md, Development), which has it"
    try:
        bioformats_fetch.fetch()
    except bioformats_fetch.UpstreamError as e:
        return f"its servers do not give it: {e}"
    return None


def start_pinned(jar: str) -> None:
    """In Bio-Formats' process, before its JVM starts: have it take the jar for its class path, and the
    environment's Java, in place of what bioio-bioformats fetches."""
    import bffile  # noqa: F401, PLC0415 (it adds the jars it fetches to scyjava's endpoints)
    import scyjava.config  # noqa: PLC0415 (optional, and for this process only)

    scyjava.config.endpoints.clear()
    scyjava.config.add_classpath(jar)
    scyjava.config.set_java_constraints(fetch="never")


class Process:
    """The spawned process Bio-Formats runs in, and another after one that ended."""

    def __init__(self, initializer: Callable[..., object] | None = None, initargs: tuple = ()) -> None:
        self.initializer, self.initargs = initializer, initargs
        self.pool: ProcessPoolExecutor | None = None
        self.ended: list[str] = []  # the call each ended process was in

    def call[T](self, f: Callable[..., T], args: tuple, seconds: float) -> T:
        if len(self.ended) >= ENDINGS:
            raise RuntimeError(f"Bio-Formats' process ended {len(self.ended)} times, in {' and '.join(self.ended)}: "
                               "no other is started")
        if self.pool is None:
            self.pool = ProcessPoolExecutor(max_workers=1, mp_context=multiprocessing.get_context("spawn"),
                                            initializer=self.initializer, initargs=self.initargs)
        try:
            return self.pool.submit(watched, f, args, seconds).result()
        except BrokenProcessPool:
            self.pool.shutdown()
            self.pool = None
            self.ended.append(f"{f.__name__}{args[:1]}")
            raise


PROCESS = Process(start_pinned, (str(bioformats_fetch.JAR),))


def available() -> bool:
    return unavailable() is None


def call[T](f: Callable[..., T], *args: Any) -> T:
    """`f(*args)` in Bio-Formats' process: `f` a module-level function, its arguments and result
    pickled. A BrokenProcessPool is of this call: the process ended in it."""
    why = unavailable()
    assert why is None, why
    return PROCESS.call(f, args, TIMEOUT)


def scenes(path: str, crop: int | None = None, pixels: Container[int] | None = None) -> list[dict[str, Any]] | None:
    """What Bio-Formats reads of the slide at `path`, in its process: of each scene, in its order, its
    `name`, and, of the scenes whose indexes are in `pixels` (every scene by default), whether its pixels have samples
    (`rgb`), its `levels` (each level's number to its pixels, TCZYX, with S last if `rgb`; of a level
    over `crop` pixels, the 512 by 512 square at its center), its `channel_names` and its
    `pixel_sizes` (X, Y, Z) at level 0. None where Bio-Formats does not open the slide."""
    from bffile._java_stuff import start_jvm  # noqa: PLC0415 (optional, and it starts a JVM: in this process only)
    from bioio_bioformats import Reader  # noqa: PLC0415 (as it)

    start_jvm()  # here, so that a JVM that does not start raises, and is not a slide it does not open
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
