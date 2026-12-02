"""First on the PYTHONPATH of an example that tools/examples.py runs: writes to the file that the variable
REFKV_EXAMPLE_ERROR names that the example started, and the exception that ended it. Its standard error does
not say which line is that: what other tasks and threads log when the interpreter exits comes after it. Any
other Python that runs there (a build's, a child of the example's) is left as it is."""

import errno
import http.client
import os
import re
import socket
import ssl
import sys
import urllib.error
from types import TracebackType

NETWORK = (ConnectionError, TimeoutError, socket.gaierror, ssl.SSLError, http.client.IncompleteRead,
           http.client.BadStatusLine)
UNREACHABLE = (errno.ENETUNREACH, errno.EHOSTUNREACH, errno.ENETDOWN, errno.EHOSTDOWN)


def network(error: BaseException | None) -> bool:
    """Whether `error` is the network's, or one its raiser put in the place of such a one (`from` it, or
    `from None`; not one that was raised while such a one was handled): no connection, one cut short, a
    timeout, HTTP 408, 429 or 5xx, of which refkv's errors have the status in their text alone."""
    while error is not None:
        if (isinstance(error, NETWORK) or (isinstance(error, OSError) and error.errno in UNREACHABLE)
                or re.search(r"\bHTTP(?: Error)? (?:408|429|5\d\d)\b", str(error))):
            return True
        if isinstance(error, urllib.error.URLError) and isinstance(error.reason, BaseException):
            error = error.reason
        else:
            error = error.__cause__ or (error.__context__ if error.__suppress_context__ else None)
    return False


def hook(kind: type[BaseException], error: BaseException, trace: TracebackType | None) -> None:
    with open(os.environ["REFKV_EXAMPLE_ERROR"], "a", encoding="utf-8", errors="replace") as f:
        f.write(f"{'network' if network(error) else 'other'}\n{kind.__name__}: {' '.join(str(error).split())}\n")
    sys.__excepthook__(kind, error, trace)


if sys.argv[:1] == [os.environ.get("REFKV_EXAMPLE")]:
    with open(os.environ["REFKV_EXAMPLE_ERROR"], "w", encoding="utf-8") as started:
        started.write("started\n")
    sys.excepthook = hook
