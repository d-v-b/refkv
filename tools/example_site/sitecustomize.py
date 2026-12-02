"""First on the PYTHONPATH of an example that tools/examples.py runs: writes to the file that the variable
REFKV_EXAMPLE_ERROR names that the example started, and then the exception that ended it, which examples.py
judges. Its standard error does not say which line is that: what other tasks and threads log when the
interpreter exits comes after it. Any other Python that runs there (a build's, a child of the example's) is
left as it is. It imports nothing that Python has not loaded by then, so that a module which the example or
refkv uses and does not import is still missing."""

import os
import sys


def hook(kind, error, trace):
    """Write `error`, and each exception its raiser put it in the place of (`from` it, or `from None`; not one
    that was being handled when it was raised), or a URLError's reason, on a line each: the names of its
    classes, its errno and its text."""
    seen = []
    with open(os.environ["REFKV_EXAMPLE_ERROR"], "a", encoding="utf-8", errors="replace") as f:
        e = error
        while isinstance(e, BaseException) and all(e is not s for s in seen):
            seen.append(e)
            names = " ".join(f"{c.__module__}.{c.__qualname__}" for c in type(e).__mro__)
            f.write(f"{names}\t{getattr(e, 'errno', None)}\t{' '.join(str(e).split())}\n")
            reason = getattr(e, "reason", None)
            e = reason if isinstance(reason, BaseException) else (
                e.__cause__ or (e.__context__ if e.__suppress_context__ else None))
    sys.__excepthook__(kind, error, trace)


if sys.argv[:1] == [os.environ.get("REFKV_EXAMPLE")]:
    with open(os.environ["REFKV_EXAMPLE_ERROR"], "w", encoding="utf-8") as started:
        started.write("started\n")
    sys.excepthook = hook
