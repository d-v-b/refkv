"""Fetches the Bio-Formats the VSI tests compare with (bioformats_process.py): one jar, of a pinned
version and digest, kept in the user's cache.

    uv run python formats/vsi/tests/bioformats_fetch.py    # `just bioformats-fetch`

bioio-bioformats would fetch its own: the newest release on the day, as about 60 jars, and a JRE.
One server that limited its clients' rate made that sleep in the tests until their watchdog ended
it, and a fetch that failed halfway left a set of jars that the next one took for whole. Here the
jar is whole or absent: it is put in place once its digest is the pinned one, and checked again
each time it is used. Java is pixi's (pixi.toml).

Exits with UPSTREAM where no server gives the jar for a reason of the server's or the network's; any
other failure (no server has the version, another digest) is an error of this file's, and status 1."""

import hashlib
import http.client
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

VERSION = "9.0.0-rc2"
SHA256 = "37a2aa0630e12470a036da0abb1ad00dc4504ba10fb16004e895f1eb1666bb86"
PATH = f"ome/bioformats_package/{VERSION}/bioformats_package-{VERSION}.jar"
SERVERS = (f"https://artifacts.openmicroscopy.org/artifactory/ome.releases/{PATH}",
           f"https://maven.scijava.org/content/groups/public/{PATH}")
JAR = Path.home() / ".cache" / "refkv" / "bioformats" / f"bioformats_package-{VERSION}.jar"
LIMIT = 120  # seconds, for each server
UPSTREAM = 75  # the exit status (sysexits.h's EX_TEMPFAIL)


class UpstreamError(Exception):
    """No server gave the jar, for a reason of the servers' or of the network's."""


def digest(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def download(url: str, to: Path, seconds: float) -> None:
    """The body at `url`, into `to`: an UpstreamError where the server or the network does not give it
    within `seconds`."""
    end = time.monotonic() + seconds
    request = urllib.request.Request(url, headers={"User-Agent": "refkv-tests"})  # noqa: S310 (SERVERS')
    try:
        with urllib.request.urlopen(request, timeout=30) as r, to.open("wb") as f:  # noqa: S310
            while chunk := r.read(1 << 16):
                if time.monotonic() > end:
                    raise UpstreamError(f"{url}: not whole after {seconds:g} s")
                f.write(chunk)
            if (length := r.headers["Content-Length"]) is not None and f.tell() != int(length):
                raise UpstreamError(f"{url}: {f.tell()} of {length} bytes")
    except urllib.error.HTTPError as e:
        if e.code in (404, 410):  # the version is not there: no outage
            raise
        raise UpstreamError(f"{url}: HTTP {e.code}") from e
    except (urllib.error.URLError, http.client.HTTPException, ConnectionError, TimeoutError) as e:
        raise UpstreamError(f"{url}: {type(e).__name__}: {e}") from e


def fetch(jar: Path = JAR, servers: tuple[str, ...] = SERVERS, sha256: str = SHA256, seconds: float = LIMIT) -> Path:
    """`jar`, fetched from the first of `servers` that gives it unless it is already there whole."""
    if jar.is_file() and digest(jar) == sha256:
        return jar
    jar.parent.mkdir(parents=True, exist_ok=True)
    refused = []
    for url in servers:
        with tempfile.TemporaryDirectory(dir=jar.parent) as d:
            part = Path(d) / jar.name
            try:
                download(url, part, seconds)
            except UpstreamError as e:
                refused.append(str(e))
                continue
            if (got := digest(part)) != sha256:
                raise ValueError(f"{url}: its SHA-256 is {got}, not {sha256}")
            part.replace(jar)
            return jar
    raise UpstreamError("; ".join(refused))


def main() -> int:
    try:
        print(fetch())
    except UpstreamError as e:
        print(f"not given by its servers: {e}", file=sys.stderr)
        return UPSTREAM
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
