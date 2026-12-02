"""Fetching Bio-Formats' jar (bioformats_fetch.py), from a server on this machine."""

import hashlib
import threading
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import override
from urllib.error import HTTPError

import pytest
from bioformats_fetch import UpstreamError, fetch

BODY = b"a jar" * 50_000
SHA = hashlib.sha256(BODY).hexdigest()


@pytest.fixture
def server() -> Iterator[str]:
    """A server whose paths answer as they are named: /jar the jar, /cut a part of it, /slow a byte at
    a time, /<status> that status."""
    stop = threading.Event()

    class Handler(BaseHTTPRequestHandler):
        @override
        def log_message(self, format: str, *args: object) -> None:
            pass

        def do_GET(self) -> None:
            name = self.path[1:]
            self.send_response(int(name) if name.isdecimal() else 200)
            self.send_header("Content-Length", "0" if name.isdecimal() else str(len(BODY)))
            self.end_headers()
            if name == "jar":
                self.wfile.write(BODY)
            elif name == "cut":
                self.wfile.write(BODY[:1000])
            elif name == "slow":
                for i in range(0, len(BODY), 1 << 16):
                    if stop.wait(0.3):
                        return
                    self.wfile.write(BODY[i:i + (1 << 16)])
            elif name == "other":
                self.wfile.write(bytes(len(BODY)))

    s = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    yield f"http://127.0.0.1:{s.server_address[1]}"
    stop.set()
    s.shutdown()


def test_fetch(tmp_path, server):
    """The jar, from the first server that gives it whole; one that is there whole, with no server asked;
    and one that is there but not whole, fetched again."""
    jar = tmp_path / "cache" / "x.jar"
    assert fetch(jar, (f"{server}/503", f"{server}/429", f"{server}/cut", f"{server}/jar"), SHA).read_bytes() == BODY
    assert [p.name for p in jar.parent.iterdir()] == ["x.jar"]
    assert fetch(jar, (), SHA) == jar
    jar.write_bytes(BODY[:10])
    assert fetch(jar, (f"{server}/jar",), SHA).read_bytes() == BODY


def test_no_server_gives_it(tmp_path, server):
    """Every reason, and nothing left."""
    jar = tmp_path / "x.jar"
    urls = (f"{server}/503", f"{server}/cut", "http://127.0.0.1:9/jar")
    with pytest.raises(UpstreamError, match=r"/503: HTTP 503; .*/cut: 1000 of 250000 bytes; .*:9/jar: URLError"):
        fetch(jar, urls, SHA)
    assert list(tmp_path.iterdir()) == []


def test_a_server_past_the_limit(tmp_path, server):
    with pytest.raises(UpstreamError, match=r"not whole after 0\.1 s"):
        fetch(tmp_path / "x.jar", (f"{server}/slow",), SHA, seconds=0.1)


def test_a_version_no_server_has(tmp_path, server):
    """Not an outage: a mistyped version must not look like one."""
    with pytest.raises(HTTPError, match="404"):
        fetch(tmp_path / "x.jar", (f"{server}/404",), SHA)


def test_another_digest(tmp_path, server):
    with pytest.raises(ValueError, match="its SHA-256 is"):
        fetch(tmp_path / "x.jar", (f"{server}/other",), SHA)
    assert list(tmp_path.iterdir()) == []
