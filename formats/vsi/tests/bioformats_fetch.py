"""Fetches what Bio-Formats needs to start (a JRE, and the jars of one version from their Maven
repositories) into the caches that bioio-bioformats reads them from, without starting it: with them
filled, Bio-Formats starts with no network.

    uv run python formats/vsi/tests/bioformats_fetch.py    # `just bioformats-fetch`

It is apart from the tests' calls of Bio-Formats (bioformats_process.py), so that a repository that
is down or limits its clients' rate is told from a Bio-Formats that does not start. A repository
that answers 429 makes jgo sleep as long as it asks for, with nothing written: here jgo's log says
which URL it was. It exits with UPSTREAM where what it fetches from does not give it, within `LIMIT`;
any other status but 0 is an error of its own."""

import faulthandler
import logging
import os
import threading
import traceback

# The version the tests compare with. bioio-bioformats' own default is the newest release, whichever
# it is on the day: another version is another reader to compare with, so it changes here.
COORDINATE = "ome:formats-gpl:9.0.0-rc2"
LIMIT = 240  # seconds
UPSTREAM = 75  # the exit status (sysexits.h's EX_TEMPFAIL)



def pin() -> None:
    """Make bioio-bioformats, once imported, start the pinned version (a version the environment
    names is kept)."""
    os.environ.setdefault("BIOFORMATS_VERSION", COORDINATE)


def fetch() -> None:
    """Fill the caches, as scyjava's `start_jvm` does before it starts the JVM: the same endpoint and
    directories, so that its own lookup finds them."""
    pin()
    import bffile._java_stuff  # noqa: F401, PLC0415 (reads the pinned version, and adds the jars to scyjava's endpoints)
    import jgo  # noqa: PLC0415
    import scyjava.config  # noqa: PLC0415
    from scyjava._jvm import resolve_java  # noqa: PLC0415

    resolve_java()
    endpoints = scyjava.config.endpoints
    jgo.build(endpoint="+".join(endpoints[:1] + sorted(endpoints[1:])), cache_dir=scyjava.config.get_cache_dir(),
              repositories=scyjava.config.get_repositories(), resolver=jgo.maven.PythonResolver(lenient=True))


def give_up() -> None:
    faulthandler.dump_traceback(all_threads=True)
    os._exit(UPSTREAM)


def main() -> int:
    from cjdk import CjdkError  # noqa: PLC0415 (as `fetch`'s)

    logging.basicConfig(level=logging.INFO)
    logging.getLogger("jgo.util.http").setLevel(logging.DEBUG)
    limit = threading.Timer(LIMIT, give_up)
    limit.daemon = True
    limit.start()
    try:
        fetch()
    # requests' and urllib's errors are OSErrors; jgo's, of an artifact no repository gave it, a RuntimeError
    except (OSError, RuntimeError, CjdkError):
        traceback.print_exc()
        return UPSTREAM
    finally:
        limit.cancel()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
