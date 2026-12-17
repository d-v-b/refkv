"""The ND2 IR (round 2): the Rust parser and its schema, the image projection
against today's profile, a file of many records, and the read planner."""

import importlib.util
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import ClassVar, override

import numpy as np
import paths
import pytest
from ir_helpers import REVISED, as_the_reference, assert_covers, assert_references_the_file
from outputs import built_in, file_run, ir_of

from refkv._narrow import integer
from refkv.errors import ResolutionError
from refkv.host.planner import FileTransport, HttpTransport
from refkv.policy import Policy

LOOPBACK = Policy(allow_private_hosts=True)  # the test servers are on 127.0.0.1
ND2S = sorted(paths.of("nd2").fixtures.glob("*.nd2"))


@pytest.mark.parametrize("path", [p for p in ND2S if p.name not in REVISED], ids=lambda p: p.name)
def test_projects_as_today_and_rebuilds(path, tmp_path):
    as_the_reference(path, tmp_path, "nd2")


def test_a_file_of_many_records_is_zarrified(tmp_path):
    """More than a million LV records, in 40 compressed chunks: the IR is valid and covers the
    file, and the output references it whole."""
    writer = paths.of("nd2").generators / "write_fixtures.py"
    spec = importlib.util.spec_from_file_location("nd2_fixtures", writer)
    assert spec is not None
    assert spec.loader is not None
    w = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(w)
    f = w.Nd2()
    f.chunk("ImageAttributesLV!", w.attributes(4, 4, 1, 16, sequence=1))
    f.chunk("ImageMetadataSeqLV|0!", w.picture([("DAPI", 0xFF0000, 1)], 0.25))
    f.chunk("ImageDataSeq|0!", w.frame_bytes(np.zeros((4, 4, 1), np.uint16), 8, False))
    chunks, records = 40, 27_500
    for k in range(chunks):
        f.chunk(f"Extra{k}LV!", w.compressed(w.level("big", [w.lv(f"k{i}", 1) for i in range(records)])))
    path = tmp_path / "big.nd2"
    f.finish(path)
    fmt, out = built_in(str(path))
    ir = ir_of(out)
    assert fmt == "nd2"
    data = path.read_bytes()
    assert_covers(ir, len(data))
    assert_references_the_file(out, data, tmp_path)


def test_frames_fold_into_one_run():
    ir = ir_of(built_in(str(paths.of("nd2").fixtures / "nd2_tz_uint16.nd2"), "u")[1])
    frames = ir.children(integer(ir.child(0, "frames")))
    assert len(frames) == 1
    run = ir.run(frames[0])
    assert run is not None
    assert run[0] == 12
    assert [ir.name(c) for c in ir.children(frames[0])] == ["header", "name", "timestamp", "pixels"]


class _Ranges(BaseHTTPRequestHandler):
    """Serves `data` by single ranges; answers 503 with Retry-After first, `fail` times."""

    data = bytes(range(256)) * 4096
    fail = 0
    multipart: bool | str = True  # or "crash"
    seen: ClassVar[list] = []

    def do_GET(self):
        cls = type(self)
        if cls.fail:
            cls.fail -= 1
            self.send_response(503)
            self.send_header("Retry-After", "0")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        spans = [tuple(map(int, r.split("-"))) for r in self.headers["Range"].removeprefix("bytes=").split(",")]
        cls.seen.append(spans)
        if len(spans) > 1:
            if cls.multipart == "crash":  # a server that fails on several ranges
                raise ConnectionResetError
            if not cls.multipart:  # a server that ignores several ranges: the whole object
                self.send_response(200)
                self.send_header("Content-Length", str(len(cls.data)))
                self.end_headers()
                self.wfile.write(cls.data)
                return
            body = b"".join(b"\r\n--XX\r\nContent-Range: bytes %d-%d/%d\r\n\r\n" % (a, b, len(cls.data))
                            + cls.data[a:b + 1] for a, b in spans) + b"\r\n--XX--\r\n"
            self.send_response(206)
            self.send_header("Content-Type", "multipart/byteranges; boundary=XX")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        a, b = spans[0][0], min(spans[0][1] + 1, len(cls.data))
        self.send_response(206)
        self.send_header("Content-Range", f"bytes {a}-{b - 1}/{len(cls.data)}")
        self.send_header("Content-Length", str(b - a))
        self.end_headers()
        self.wfile.write(cls.data[a:b])

    @override
    def log_message(self, format, *args):
        pass


@pytest.fixture
def server():
    srv = ThreadingHTTPServer(("127.0.0.1", 0), _Ranges)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    _Ranges.seen, _Ranges.fail, _Ranges.multipart = [], 0, True
    yield f"http://127.0.0.1:{srv.server_port}/f"
    srv.shutdown()


def test_transport_retries_honoring_retry_after(server):
    _Ranges.fail = 2
    t = HttpTransport(server, LOOPBACK, base_delay=0.01)
    assert t.size == len(_Ranges.data)
    assert t.head[1] == _Ranges.data[:1 << 16]
    assert t.fetch([(10, 15)])[0] == [_Ranges.data[10:15]]
    assert t.retries == 2


def test_transport_packs_ranges_where_the_server_answers_them(server):
    spans = [(k * 2500, k * 2500 + 7) for k in range(40)]
    for multipart in (True, False, "crash"):
        _Ranges.multipart = multipart
        got, _ = HttpTransport(server, LOOPBACK).fetch(spans)
        # a server that answers several ranges with the whole object (its body unread), or
        # fails on them: None, and the run plans single ranges
        assert got == ([_Ranges.data[a:b] for a, b in spans] if multipart is True else None)


def test_transport_does_not_retry_a_missing_object():
    class Missing(BaseHTTPRequestHandler):
        seen = 0

        def do_GET(self):
            Missing.seen += 1
            self.send_response(404)
            self.send_header("Content-Length", "0")
            self.end_headers()

        @override
        def log_message(self, format, *args):
            pass

    srv = ThreadingHTTPServer(("127.0.0.1", 0), Missing)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    try:
        with pytest.raises(OSError, match="HTTP 404"):
            HttpTransport(f"http://127.0.0.1:{srv.server_port}/f", LOOPBACK, base_delay=0.01)
        assert Missing.seen == 1
    finally:
        srv.shutdown()


def test_transport_refuses_a_private_host_by_default(server):
    with pytest.raises(ResolutionError, match="allow_private_hosts"):
        HttpTransport(server)


def test_drive_reads_through_the_planner(server):
    """A run over the server: each batch's bytes as asked, the planner's counts."""
    nd2 = (paths.of("nd2").fixtures / "nd2_tz_uint16.nd2").read_bytes()
    _Ranges.data = nd2
    try:
        t = HttpTransport(server, LOOPBACK)
        ir, facts, stats = file_run("nd2", t, 4)
        local = file_run("nd2", FileTransport(str(paths.of("nd2").fixtures / "nd2_tz_uint16.nd2")), 4)
        assert ir.digest() == local[0].digest()
        assert facts == local[1]
        # the file is smaller than the request that opened it: every range is served from it
        assert stats["requests"] == 0
        assert stats["served_ahead"] == stats["ranges"]
    finally:
        _Ranges.data = bytes(range(256)) * 4096
