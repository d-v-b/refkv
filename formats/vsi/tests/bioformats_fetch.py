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
import re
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
    """No server gave the jar, at least one for a reason of its own or of the network's."""


def digest(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def body(request: urllib.request.Request, seconds: float) -> bytes:
    """The body `request` gives, whole: an OSError or an HTTPException of the server's or the network's where it
    does not come within `seconds`."""
    end = time.monotonic() + seconds
    got = bytearray()
    with urllib.request.urlopen(request, timeout=min(30, seconds)) as r:  # noqa: S310
        while chunk := r.read1(1 << 16):  # what has come: `read` would wait for all it asks for
            got += chunk
            if time.monotonic() > end:
                raise TimeoutError(f"not whole after {seconds:g} s")
        if (length := r.headers["Content-Length"]) is not None and len(got) != int(length):
            raise http.client.IncompleteRead(bytes(got), int(length) - len(got))
    return bytes(got)


def fetch(jar: Path = JAR, servers: tuple[str, ...] = SERVERS, sha256: str = SHA256, seconds: float = LIMIT) -> Path:
    """`jar`, fetched from the first of `servers` that gives it unless it is already there whole. Where
    every server answers, and none with this jar (it has no such version, or another digest), a
    ValueError; else an UpstreamError."""
    if jar.is_file() and digest(jar) == sha256:
        return jar
    jar.parent.mkdir(parents=True, exist_ok=True)
    why, outage = [], False
    for url in servers:
        if not re.fullmatch(r"https?://[!-~]+", url):  # an error of the pin's, and no outage
            raise ValueError(f"not a URL: {url!r}")
        request = urllib.request.Request(url, headers={"User-Agent": "refkv-tests"})  # noqa: S310 (SERVERS')
        try:
            data = body(request, seconds)
        # an HTTPError, a URLError and a timeout are OSErrors; an answer that is not HTTP's form, a ValueError
        except (OSError, http.client.HTTPException, ValueError) as e:
            why.append(f"{url}: {type(e).__name__}: {e}")
            outage |= not (isinstance(e, urllib.error.HTTPError) and e.code in (404, 410))
            continue
        if (got := hashlib.sha256(data).hexdigest()) != sha256:
            why.append(f"{url}: its SHA-256 is {got}, not {sha256}")
            continue
        with tempfile.TemporaryDirectory(dir=jar.parent) as d:
            part = Path(d) / jar.name
            part.write_bytes(data)
            try:
                part.replace(jar)
            except PermissionError:  # Windows: another process put it there and its JVM has it open
                if digest(jar) != sha256:
                    raise
        return jar
    raise (UpstreamError if outage else ValueError)("; ".join(why))


def main() -> int:
    try:
        print(fetch())
    except UpstreamError as e:
        print(f"not given by its servers: {e}", file=sys.stderr)
        return UPSTREAM
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
