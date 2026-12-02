"""Bio-Formats' process (bioformats_process.py), with no Java: what a call gives, and what a process that
ends does."""

import os
import time
from concurrent.futures.process import BrokenProcessPool

import pytest
from bioformats_process import ENDINGS, Process

LIMIT = 60  # seconds: past what starting a process takes


def double(x: int) -> int:
    return 2 * x


def end(code: int) -> None:
    os._exit(code)


def refuse(message: str) -> None:
    raise ValueError(message)


def test_calls():
    """A call gives its function's result, in one process for every call, and after one that ended,
    in another."""
    process = Process()
    assert process.call(double, (2,), LIMIT) == 4
    first = process.call(os.getpid, (), LIMIT)
    assert first == process.call(os.getpid, (), LIMIT) != os.getpid()
    with pytest.raises(BrokenProcessPool):
        process.call(end, (3,), LIMIT)
    assert process.call(os.getpid, (), LIMIT) != first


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
