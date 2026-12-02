"""Fetching Bio-Formats' jar (bioformats_fetch.py), from a server on this machine."""

import hashlib
import threading
import time
from collections.abc import Iterator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import override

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
                for i in range(600):
                    if stop.wait(0.1):
                        return
                    self.wfile.write(BODY[i:i + 1])
            elif name == "other":
                self.wfile.write(bytes(len(BODY)))

    s = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    yield f"http://127.0.0.1:{s.server_address[1]}"
    stop.set()
    s.shutdown()


def test_fetch(tmp_path, server):
    """The jar, from the first server that gives it whole, whatever the ones before it answer; one that is
    there whole, with no server asked; and one that is there but not whole, fetched again."""
    jar = tmp_path / "cache" / "x.jar"
    before = tuple(f"{server}/{name}" for name in ("503", "429", "404", "cut", "other"))
    assert fetch(jar, (*before, f"{server}/jar"), SHA).read_bytes() == BODY
    assert [p.name for p in jar.parent.iterdir()] == ["x.jar"]
    assert fetch(jar, (), SHA) == jar
    jar.write_bytes(BODY[:10])
    assert fetch(jar, (f"{server}/jar",), SHA).read_bytes() == BODY


def test_no_server_gives_it(tmp_path, server):
    """An outage where one server's reason is one, with every reason, and nothing left."""
    urls = (f"{server}/404", f"{server}/other", f"{server}/503", f"{server}/cut", "http://127.0.0.1:9/jar")
    reasons = r"/404: .*/other: its SHA-256.*/503: .*/cut: IncompleteRead.*:9/jar: URLError"
    with pytest.raises(UpstreamError, match=reasons):
        fetch(tmp_path / "x.jar", urls, SHA)
    assert list(tmp_path.iterdir()) == []


def test_a_server_past_the_limit(tmp_path, server):
    """One that sends a few bytes at a time, each within the socket's timeout."""
    start = time.monotonic()
    with pytest.raises(UpstreamError, match=r"not whole after 3 s"):
        fetch(tmp_path / "x.jar", (f"{server}/slow",), SHA, seconds=3)
    assert time.monotonic() - start < 30  # /slow takes over a minute


def test_a_jar_no_server_has(tmp_path, server):
    """Every server answers: a mistyped version, or another digest, must not look like an outage."""
    with pytest.raises(ValueError, match=r"HTTPError: HTTP Error 404.*its SHA-256 is"):
        fetch(tmp_path / "x.jar", (f"{server}/404", f"{server}/other"), SHA)
    assert list(tmp_path.iterdir()) == []


def test_a_malformed_url(tmp_path):
    with pytest.raises(ValueError, match=r"not a URL: 'https://a\.test/9\.0 rc2\.jar'"):
        fetch(tmp_path / "x.jar", ("https://a.test/9.0 rc2.jar",), SHA)
