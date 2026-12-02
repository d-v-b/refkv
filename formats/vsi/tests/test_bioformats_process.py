"""Bio-Formats' process and its fetching (bioformats_process.py), with neither Java nor the network: what
a call gives, and what a process that ends, and a fetch that does not succeed, do."""

import os
import sys
import time
from concurrent.futures.process import BrokenProcessPool

import pytest
from bioformats_fetch import UPSTREAM
from bioformats_process import ENDINGS, Process, fetch

LIMIT = 60  # seconds: past what starting a process takes


def double(x: int) -> int:
    return 2 * x


def end(code: int) -> None:
    os._exit(code)


def refuse(message: str) -> None:
    raise ValueError(message)


def test_calls_and_a_fetch_that_succeeds():
    """A call gives its function's result, in one process for every call, and after one that ended,
    in another; a fetch that succeeds has no reason against it."""
    process = Process()
    assert process.call(double, (2,), LIMIT) == 4
    first = process.call(os.getpid, (), LIMIT)
    assert first == process.call(os.getpid, (), LIMIT) != os.getpid()
    with pytest.raises(BrokenProcessPool):
        process.call(end, (3,), LIMIT)
    assert process.call(os.getpid, (), LIMIT) != first
    assert fetch((sys.executable, "-c", "pass"), LIMIT) is None


def test_a_call_that_raises():
    """The exception comes back as text, and its process goes on."""
    process = Process()
    pid = process.call(os.getpid, (), LIMIT)
    with pytest.raises(RuntimeError, match="ValueError: no such slide"):
        process.call(refuse, ("no such slide",), LIMIT)
    assert process.call(os.getpid, (), LIMIT) == pid


def test_a_call_past_its_limit():
    """The watchdog ends the process, and the call fails."""
    with pytest.raises(BrokenProcessPool):
        Process().call(time.sleep, (LIMIT,), 1)


def test_processes_that_keep_ending():
    """After ENDINGS processes ended, a call starts no other, and says in which calls they did."""
    process = Process()
    for _ in range(ENDINGS):
        with pytest.raises(BrokenProcessPool):
            process.call(end, (3,), LIMIT)
    with pytest.raises(RuntimeError, match=rf"ended {ENDINGS} times, in end\(3,\) and end\(3,\)"):
        process.call(double, (2,), LIMIT)


def test_a_fetch_its_upstream_refuses():
    """A reason, with what it wrote."""
    code = f"import sys; print('HTTP 503', file=sys.stderr); sys.exit({UPSTREAM})"
    assert fetch((sys.executable, "-c", code), LIMIT) == "fetching it failed: HTTP 503\n"


def test_a_fetch_with_an_error_of_its_own():
    """Not a reason to skip: it raises."""
    with pytest.raises(RuntimeError, match=r"(?s)exited with 1: .*NameError"):
        fetch((sys.executable, "-c", "undefined"), LIMIT)


def test_a_fetch_past_its_limit():
    """A fetch that waits too long is a reason, with what it wrote before: whom it waits for."""
    code = "import sys, time; print('Rate-limited by X', file=sys.stderr, flush=True); time.sleep(60)"
    why = fetch((sys.executable, "-c", code), 3)
    assert why is not None
    assert why.startswith("fetching it took over 3 s: Rate-limited by X")
