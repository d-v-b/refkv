"""vzip reader of revision 12: the ZIP binding (spec/bindings/vzip.md §10
<https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#10-zip-container>, §11
<https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#11-entries>, §12
<https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#12-page-index-optional>, §13
<https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#13-reading-a-vzip-archive>)
and the reading of reference values (spec/refkv.md §4
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#4-messages>, §5
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>, §6
<https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#6-reading>).

Written from revision 7, and brought to revision 12 for what reading a local archive needs: the
zip64 end records in every archive and large entries (revision 11), range checksums and the
recorded revision (revision 9), the limits of the reader policy's rules 4 to 6 (revisions 9 and
11.6), and URI resolution (revision 12, uri.py). It does not apply the policy's rules 1 to 3 and
7 (which schemes and hosts a source may name): it reads `file`, `http` and `https` sources from
any host."""

import bisect
import os
import re
import stat
import struct
import zlib

from . import httpfetch, pb
from . import uri as urimod
from ._narrow import integer, mapping, sequence, string
from .errors import VzError

HIDDEN = b"__vz__/"
SOURCES_KEY = b"__vz__/sources"
INDEX_KEY = b"__vz__/index"
FORMAT_KEYS = (SOURCES_KEY, INDEX_KEY)
EOCD_SIG = 0x06054B50
Z64_EOCD_SIG = 0x06064B50
Z64_LOC_SIG = 0x07064B50
CD_SIG = 0x02014B50
ID_RANGE = 0x7A76
ID_CONCAT = 0x7A77
MAX_PAYLOAD = 65519
MAX64 = (1 << 64) - 1

U32 = 0xFFFFFFFF

# Documented resource limits (spec/refkv.md §6.7
# <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>, §8
# <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#8-security-considerations>):
# a single request (window of a value, inflated body of a bytes entry, or HTTP response body) may
# use at most DEFAULT_LIMIT bytes (a request error);
DEFAULT_LIMIT = 1 << 30
# the source table and the page index, inflated, at most OPEN_LIMIT bytes (rule 6; an archive error);
OPEN_LIMIT = 256 << 20
# a source table at most MAX_SOURCES sources (rule 4; an archive error);
MAX_SOURCES = 1 << 22
# one get of a reference at most MAX_READS reads of url sources, and at most MAX_BYTES bytes
# fetched and MAX_BYTES bytes built from (rule 5; a request error, before any source is read).
MAX_READS = 1024
MAX_BYTES = 1 << 31

ETAG_RE = re.compile(rb'"[\x21\x23-\x7e]*"')


def _pread_at(fd, n, off):
    """os.pread, which Windows lacks: there, a seek and a read (this reader is not
    shared between threads)."""
    if hasattr(os, "pread"):
        return os.pread(fd, n, off)
    os.lseek(fd, off, os.SEEK_SET)
    return os.read(fd, n)


def _arch(msg):
    return VzError("archive", msg)


def _entry(msg):
    return VzError("entry", msg)


def _body(msg):
    return VzError("body", msg)


def _payload(msg):
    return VzError("payload", msg)


def _res(msg):
    return VzError("resolution", msg)


def inflate_clean(data, expected, limit, errcls):
    """Inflate a raw DEFLATE body that must be exactly one complete stream.

    expected: required uncompressed size, or None.
    """
    cap = expected if expected is not None else limit
    if cap > limit:
        raise VzError("request", f"inflated size {cap} exceeds the resource limit")
    d = zlib.decompressobj(-15)
    try:
        out = d.decompress(data, cap + 1)
    except zlib.error as e:
        raise VzError(errcls, f"DEFLATE body is corrupt: {e}") from e
    if len(out) > cap:
        if expected is None:
            raise VzError("request", "inflated size exceeds the resource limit")
        raise VzError(errcls, f"DEFLATE body inflates to more than {expected} bytes")
    if not d.eof:
        raise VzError(errcls, "DEFLATE body is truncated (stream does not end)")
    if d.unused_data or d.unconsumed_tail:
        raise VzError(errcls, "DEFLATE body has trailing bytes after the stream")
    if expected is not None and len(out) != expected:
        raise VzError(errcls, f"DEFLATE body inflates to {len(out)} bytes, expected {expected}")
    return out


class Rec:
    """A central directory record, structurally parsed."""
    __slots__ = ("crc", "csize", "extra", "flags", "method", "name", "offset", "usize")

    def __init__(self, name, flags, method, crc, csize, usize, offset, extra):
        self.name = name
        self.flags = flags
        self.method = method
        self.crc = crc
        self.csize = csize
        self.usize = usize
        self.offset = offset
        self.extra = extra


def parse_records(buf):
    """Parse a sequence of whole CD records exactly filling buf. Raises ValueError."""
    pos = 0
    n = len(buf)
    recs = []
    while pos < n:
        if n - pos < 46:
            raise ValueError(f"truncated central directory record at {pos}")
        (sig, _vm, _vn, flags, method, _t, _d, crc, csize, usize, nl, el, cl,
         _disk, _ia, _ea, off) = struct.unpack_from("<IHHHHHHIIIHHHHHII", buf, pos)
        if sig != CD_SIG:
            raise ValueError(f"bad central directory record signature at {pos}")
        total = 46 + nl + el + cl
        if pos + total > n:
            raise ValueError(f"central directory record at {pos} overruns")
        name = bytes(buf[pos + 46:pos + 46 + nl])
        extra = bytes(buf[pos + 46 + nl:pos + 46 + nl + el])
        recs.append(Rec(name, flags, method, crc, csize, usize, off, extra))
        pos += total
    return recs


def valid_key_bytes(name):
    if not name:
        return False
    try:
        name.decode("utf-8", "strict")
    except UnicodeDecodeError:
        return False
    return True


class Entry:
    __slots__ = ("body_off", "csize", "kind", "method", "payload", "ref_id", "usize")

    def __init__(self, kind, method, body_off, csize, usize, ref_id=None, payload=None):
        self.kind = kind
        self.method = method
        self.body_off = body_off
        self.csize = csize
        self.usize = usize
        self.ref_id = ref_id
        self.payload = payload


def analyze(rec):
    """Classify a record and compute its body location; raises entry errors (§11.1
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#111-classification>, §10.1
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#101-structure> rule 7, §10.2
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#102-zip64>, §13.3
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#133-errors>)."""
    blocks = []
    ex = rec.extra
    pos = 0
    while pos < len(ex):
        if len(ex) - pos < 4:
            raise _entry("extra field does not parse")
        hid, sz = struct.unpack_from("<HH", ex, pos)
        if pos + 4 + sz > len(ex):
            raise _entry("extra field does not parse")
        blocks.append((hid, ex[pos + 4:pos + 4 + sz]))
        pos += 4 + sz
    refs = [b for b in blocks if b[0] in (ID_RANGE, ID_CONCAT)]
    if len(refs) > 1:
        raise _entry(f"record has {len(refs)} reference blocks")
    z64 = [b for b in blocks if b[0] == 0x0001]
    if len(z64) > 1:
        raise _entry("record has more than one ZIP64 extra block")
    block = z64[0][1] if z64 else None
    if (rec.usize == U32) != (rec.csize == U32):
        raise _entry("record has exactly one size field of 0xFFFFFFFF")
    large = rec.usize == U32  # both size fields are all ones: the sizes are in the ZIP64 block
    usize, csize, at = rec.usize, rec.csize, 0
    if large:
        if block is None or len(block) < 16:
            raise _entry("large entry without the sizes in a ZIP64 extra block")
        usize, csize = struct.unpack_from("<QQ", block, 0)
        at = 16
    off = rec.offset
    if off == U32:
        if block is None or len(block) < at + 8:
            raise _entry("local header offset is 0xFFFFFFFF without a ZIP64 offset")
        off = struct.unpack_from("<Q", block, at)[0]
    if rec.flags & 1:
        raise _entry("entry is encrypted")
    if rec.method not in (0, 8):
        raise _entry(f"unsupported compression method {rec.method}")
    # a large entry's local header has the 20-byte ZIP64 field (§10.1 rule 4)
    body = off + 30 + len(rec.name) + (20 if large else 0)
    if refs:
        if rec.method != 0:
            raise _entry(f"reference entry uses method {rec.method}")
        if large:
            raise _entry("reference entry is large")
        return Entry("reference", 0, body, csize, usize, refs[0][0], refs[0][1])
    if large and rec.method != 0:
        raise _entry(f"large entry uses method {rec.method}")
    return Entry("bytes", rec.method, body, csize, usize)


class Part:
    __slots__ = ("crc", "data", "length", "offset", "size", "source")

    def __init__(self, source, offset, length, data, crc=None):
        self.source = source
        self.offset = offset
        self.length = length
        self.data = data
        self.crc = crc
        self.size = len(data) if data is not None else length


def _crc32c_table():
    table = []
    for n in range(256):
        c = n
        for _ in range(8):
            c = (c >> 1) ^ 0x82F63B78 if c & 1 else c >> 1
        table.append(c)
    return table


_CRC32C = _crc32c_table()


def crc32c(data):
    """The CRC-32C (Castagnoli, RFC 3720 §B.4) of `data` (spec/refkv.md §4.2)."""
    c = 0xFFFFFFFF
    for b in data:
        c = _CRC32C[(c ^ b) & 0xFF] ^ (c >> 8)
    return c ^ 0xFFFFFFFF


def decode_payload(ref_id, payload, nsources):
    """Decode and check a reference payload (spec/bindings/vzip.md §11.3
    <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#113-reference-entries>, spec/refkv.md §4.2
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>, §4.3
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#43-concat>). Raises payload errors."""
    if len(payload) > MAX_PAYLOAD:
        raise _payload(f"reference payload is {len(payload)} bytes, more than {MAX_PAYLOAD}")
    try:
        if ref_id == ID_RANGE:
            ranges = [pb.decode(payload, pb.RANGE)]
        else:
            ranges = sequence(pb.decode(payload, pb.CONCAT).get("parts", []), "parts")
    except pb.MalformedError as e:
        raise _payload(f"malformed reference payload: {e}") from e
    parts = []
    total = 0
    for r in map(mapping, ranges):
        src, off, ln = integer(r.get("source", 0)), integer(r.get("offset", 0)), integer(r.get("length", 0))
        data, crc = r.get("data"), r.get("crc32c")
        if data is not None:
            if src or off or ln:
                raise _payload("literal range has non-zero source/offset/length")
            if crc is not None:
                raise _payload("literal range has a crc32c")
        else:
            if src >= nsources:
                raise _payload(f"range source {src} out of bounds ({nsources} sources)")
            if off + ln > MAX64:
                raise _payload("range offset + length exceeds 2^64-1")
        p = Part(src, off, ln, data, crc)
        total += p.size
        parts.append(p)
    if total > MAX64:
        raise _payload("reference size exceeds 2^64-1")
    return parts, total


def window(n, req):
    kind = req[0]
    if kind == "whole":
        return 0, n
    if kind == "range":
        return min(req[1], n), min(req[2], n)
    if kind == "offset":
        return min(req[1], n), n
    if kind == "suffix":
        return max(n - req[1], 0), n
    raise ValueError(req)


class Source:
    __slots__ = ("etag", "kind", "mnf", "size", "value")

    def __init__(self, kind, value, size, etag, mnf):
        self.kind = kind
        self.value = value
        self.size = size
        self.etag = etag
        self.mnf = mnf


class Archive:
    def __init__(self, path, base_uri=None, limit=DEFAULT_LIMIT):
        self.limit = limit
        self._fd = None
        try:
            self._fd = os.open(path, os.O_RDONLY | getattr(os, "O_BINARY", 0))
            st = os.fstat(self._fd)
            if stat.S_ISDIR(st.st_mode):
                raise _arch("archive path is a directory")
            self.file_size = st.st_size
        except OSError as e:
            self.close()
            raise _arch(f"cannot open archive: {e}") from e
        self.base_uri = base_uri if base_uri is not None else urimod.path_to_file_uri(path)
        self._value_cache = {}
        self._page_cache = {}
        try:
            self._open()
        except VzError as e:
            self.close()
            if e.cls != "archive":
                raise VzError("archive", str(e)) from e
            raise
        except OSError as e:
            self.close()
            raise _arch(f"I/O error while opening: {e}") from e

    def close(self):
        if self._fd is not None:
            os.close(self._fd)
            self._fd = None

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.close()

    def _pread(self, off, n):
        out = bytearray()
        while len(out) < n:
            chunk = _pread_at(self._fd, n - len(out), off + len(out))
            if not chunk:
                raise OSError("unexpected end of file")
            out += chunk
        return bytes(out)

    def _within(self, off, size):
        return off + size <= self.file_size

    # ------------------------------------------------------------ open (§13.1
    # <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#131-opening>)

    def _open(self):
        fs = self.file_size
        eocd = None
        clen = 0
        if fs >= 60:
            b = self._pread(fs - 60, 22)
            if struct.unpack_from("<I", b)[0] == EOCD_SIG and struct.unpack_from("<H", b, 20)[0] == 38:
                eocd, clen = fs - 60, 38
        if eocd is None and fs >= 44:
            b = self._pread(fs - 44, 22)
            if struct.unpack_from("<I", b)[0] == EOCD_SIG and struct.unpack_from("<H", b, 20)[0] == 22:
                eocd, clen = fs - 44, 22
        if eocd is None:
            raise _arch("not a vzip archive: no end of central directory record with a vzip comment")
        comment = self._pread(eocd + 22, clen)
        if comment[:5] != b"vzip/":
            raise _arch("not a vzip archive: comment does not start with vzip/")
        if comment[5:6] != b"0":
            raise _arch(f"unsupported vzip format version {comment[5:6]!r}")
        self.sources_offset, self.sources_size = struct.unpack_from("<QQ", comment, 6)
        self.paged = clen == 38
        if self.paged:
            self.index_offset, self.index_size = struct.unpack_from("<QQ", comment, 22)

        # every archive has the zip64 end records, and the directory's size and offset are the
        # zip64 record's; the end record's counts, size and offset are ignored (§10.2
        # <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#102-zip64>)
        if eocd < 20:
            raise _arch("zip64 end of central directory locator missing")
        loc = self._pread(eocd - 20, 20)
        lsig, _ldisk, z64off, _ndisks = struct.unpack("<IIQI", loc)
        if lsig != Z64_LOC_SIG:
            raise _arch("zip64 end of central directory locator missing")
        if not self._within(z64off, 56):
            raise _arch("zip64 end of central directory record outside the file")
        z = self._pread(z64off, 56)
        (zsig, zsize, _vm, _vn, _dk, _cdk, _n1, _n2, cd_size, cd_off) = struct.unpack("<IQHHIIQQQQ", z)
        if zsig != Z64_EOCD_SIG:
            raise _arch("bad zip64 end of central directory record signature")
        if zsize != 44:
            raise _arch(f"zip64 end of central directory record size is {zsize}, not 44")
        if not self._within(cd_off, cd_size):
            raise _arch("central directory lies outside the file")
        self.cd_off, self.cd_size = cd_off, cd_size

        # format entries
        if not self._within(self.sources_offset, self.sources_size):
            raise _arch("__vz__/sources body lies outside the file")
        self.sources_raw = inflate_clean(self._pread(self.sources_offset, self.sources_size),
                                         None, OPEN_LIMIT, "archive")
        self.sources = self._parse_sources(self.sources_raw)
        if self.paged:
            if not self._within(self.index_offset, self.index_size):
                raise _arch("__vz__/index body lies outside the file")
            self.index_raw = inflate_clean(self._pread(self.index_offset, self.index_size),
                                           None, OPEN_LIMIT, "archive")
            self._parse_index(self.index_raw)
        else:
            self.index_raw = None
            try:
                recs = parse_records(self._pread(cd_off, cd_size))
            except ValueError as e:
                raise _arch(f"central directory does not parse: {e}") from e
            self.records = {}
            for r in recs:
                if r.name == INDEX_KEY:
                    raise _arch("archive without a page index has an __vz__/index entry")
                if valid_key_bytes(r.name):
                    self.records.setdefault(r.name, r)

    def _parse_sources(self, raw):
        try:
            t = pb.decode(raw, pb.SOURCE_TABLE)
        except pb.MalformedError as e:
            raise _arch(f"source table is malformed: {e}") from e
        out = []
        listed = sequence(t.get("sources", []), "sources")
        if len(listed) > MAX_SOURCES:
            raise _arch(f"source table has {len(listed)} sources, more than {MAX_SOURCES}")
        for i, s in enumerate(map(mapping, listed)):
            kind = s.get("kind")
            if kind is None:
                raise _arch(f"source {i} has no kind")
            k, v = sequence(kind)
            if k in ("url", "key") and v == "":
                raise _arch(f"source {i} has an empty {k}")
            size, etag, mnf = s.get("size"), s.get("etag"), s.get("modified_not_after")
            if k != "url" and (size is not None or etag is not None or mnf is not None):
                raise _arch(f"source {i}: pin on a {k} source")
            if etag is not None and not ETAG_RE.fullmatch(string(etag).encode("utf-8")):
                raise _arch(f"source {i}: etag pin is not a strong entity tag")
            out.append(Source(k, v, size, etag, mnf))
        return out

    def _parse_index(self, raw):
        try:
            idx = pb.decode(raw, pb.CD_INDEX)
        except pb.MalformedError as e:
            raise _arch(f"page index is malformed: {e}") from e
        self.pages = []
        expect = 0
        prev = None
        for i, p in enumerate(map(mapping, sequence(idx.get("pages", []), "pages"))):
            fk = string(p.get("first_key", "")).encode("utf-8")
            off, ln = integer(p.get("offset", 0)), integer(p.get("length", 0))
            if not fk:
                raise _arch(f"page index is malformed: page {i} has an empty first_key")
            if ln == 0:
                raise _arch(f"page index is malformed: page {i} has length 0")
            if off + ln > self.cd_size:
                raise _arch(f"page index is malformed: page {i} lies outside the central directory")
            if off != expect:
                raise _arch("page index is malformed: pages are not contiguous from offset 0")
            if prev is not None and not prev < fk:
                raise _arch("page index is malformed: first_key values do not strictly increase")
            prev = fk
            expect = off + ln
            self.pages.append((fk, off, ln))
        self.first_keys = [p[0] for p in self.pages]
        self.pinned = {}
        for i, p in enumerate(map(mapping, sequence(idx.get("pinned", []), "pinned"))):
            k = string(p.get("key", "")).encode("utf-8")
            if not k:
                raise _arch(f"page index is malformed: pinned entry {i} has an empty key")
            if k in self.pinned:
                raise _arch("page index is malformed: pinned key listed twice")
            if k in FORMAT_KEYS:
                raise _arch("page index is malformed: pinned key is a format entry")
            m = p.get("method", 0)
            if m not in (0, 8):
                raise _arch(f"page index is malformed: pinned method {m}")
            doff, csize, size = p.get("data_offset", 0), p.get("csize", 0), p.get("size", 0)
            if (integer(size) >= U32 or integer(csize) >= U32) and m != 0:
                raise _arch("page index is malformed: a pinned large entry is not STORED")
            if not self._within(doff, csize):
                raise _arch("page index is malformed: pinned body lies outside the file")
            self.pinned[k] = Entry("bytes", m, doff, csize, size)

    # ------------------------------------------------------------ lookup (§12.2
    # <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#122-lookup>)

    def _page(self, i):
        c = self._page_cache.get(i)
        if c is None:
            _fk, off, ln = self.pages[i]
            try:
                recs = parse_records(self._pread(self.cd_off + off, ln))
                d = {}
                for r in recs:
                    d.setdefault(r.name, r)
                c = d
            except (ValueError, OSError) as e:
                c = VzError("entry", f"central directory page {i} cannot be parsed: {e}")
            self._page_cache[i] = c
        if isinstance(c, VzError):
            raise c
        return c

    def _lookup(self, k):
        """Return an Entry, None (missing), or raise an entry error. k must not be a format key."""
        if self.paged:
            e = self.pinned.get(k)
            if e is not None:
                return e
            i = bisect.bisect_right(self.first_keys, k) - 1
            if i < 0:
                return None
            rec = self._page(i).get(k)
        else:
            rec = self.records.get(k)
        if rec is None:
            return None
        return analyze(rec)

    # ------------------------------------------------------------ bodies

    def _check_body(self, e):
        if not self._within(e.body_off, e.csize):
            raise _body("entry body lies outside the file")
        if e.method == 0 and e.csize != e.usize:
            raise _body(f"STORED entry has compressed size {e.csize} != uncompressed size {e.usize}")

    def _bytes_value(self, e, a, b):
        """Bytes [a, b) of a bytes entry's value (a <= b <= usize). Raises body/request errors."""
        self._check_body(e)
        if e.method == 8:
            key = (e.body_off, e.csize, e.usize)
            v = self._value_cache.get(key)
            if v is None:
                v = inflate_clean(self._pread(e.body_off, e.csize), e.usize, self.limit, "body")
                if len(self._value_cache) > 64:
                    self._value_cache.clear()
                self._value_cache[key] = v
            return v[a:b]
        if b - a > self.limit:
            raise VzError("request", "request exceeds the resource limit")
        return self._pread(e.body_off + a, b - a)

    # ------------------------------------------------------------ operations (§13.2
    # <https://github.com/d-v-b/refkv/blob/main/spec/bindings/vzip.md#132-operations>)

    @staticmethod
    def _key_bytes(key):
        if isinstance(key, bytes):
            return key
        return key.encode("utf-8", "surrogatepass")

    @staticmethod
    def _check_request(req):
        if req[0] == "range" and req[1] > req[2]:
            raise VzError("request", f"range start {req[1]} > end {req[2]}")

    def classify(self, key):
        k = self._key_bytes(key)
        if k.startswith(HIDDEN):
            return "missing"
        e = self._lookup(k)
        return "missing" if e is None else e.kind

    def get(self, key, req=("whole",)):
        self._check_request(req)
        k = self._key_bytes(key)
        if k.startswith(HIDDEN):
            return None
        e = self._lookup(k)
        if e is None:
            return None
        if e.kind == "bytes":
            self._check_body(e)
            a, b = window(e.usize, req)
            return self._bytes_value(e, a, b)
        return self._get_reference(e, req)

    def raw(self, key):
        k = self._key_bytes(key)
        if k == SOURCES_KEY:
            return self.sources_raw
        if k == INDEX_KEY:
            return self.index_raw
        e = self._lookup(k)
        if e is None:
            return None
        if e.kind == "reference":
            self._check_body(e)
            if e.usize > self.limit:
                raise VzError("request", "request exceeds the resource limit")
            return self._pread(e.body_off, e.csize)
        return self._bytes_value(e, 0, e.usize)

    def list(self, prefix=""):
        p = self._key_bytes(prefix)
        keys = set()
        if not self.paged:
            for name in self.records:
                if name.startswith(p) and not name.startswith(HIDDEN):
                    keys.add(name)
        else:
            for name in self.pinned:
                if name.startswith(p) and not name.startswith(HIDDEN):
                    keys.add(name)
            n = len(self.pages)
            for i in range(n):
                lo = self.pages[i][0]
                hi = self.pages[i + 1][0] if i + 1 < n else None
                if (hi is None or p < hi) and (lo <= p or lo.startswith(p)):
                    for name in self._page(i):
                        if (valid_key_bytes(name) and name.startswith(p) and not name.startswith(HIDDEN)
                                and lo <= name and (hi is None or name < hi)):
                            keys.add(name)
        return [k.decode("utf-8") for k in sorted(keys)]

    # ------------------------------------------------------------ references (spec/refkv.md §6.3
    # <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#63-resolving-a-reference>)

    def _get_reference(self, e, req):
        parts, n = decode_payload(e.ref_id, e.payload, len(self.sources))
        a, b = window(n, req)
        if b - a > self.limit:
            raise VzError("request", f"request of {b - a} bytes exceeds the resource limit")
        needed = []  # (part, i, j): the part's bytes [i, j) of the window, of each range it overlaps
        pos = 0
        for part in parts:
            lo, hi = max(a, pos), min(b, pos + part.size)
            if lo < hi:
                needed.append((part, lo - pos, hi - pos))
            pos += part.size
        self._check_get_limits(needed)
        out = bytearray()
        for part, i, j in needed:
            if part.data is not None:
                out += part.data[i:j]
            elif part.crc is not None:  # read whole, and checked before any byte is returned
                whole = self._read_source(part.source, part.offset, part.offset + part.length)
                if crc32c(whole) != part.crc:
                    raise _res(f"source {part.source}: the range's bytes do not match its crc32c")
                out += whole[i:j]
            else:
                out += self._read_source(part.source, part.offset + i, part.offset + j)
        return bytes(out)

    def _check_get_limits(self, needed):
        """Rule 5 of the reader policy (spec/refkv.md §6.7
        <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>):
        a request error, before any source is read, for a get that would make more than MAX_READS
        reads of url sources (this reader combines none), or fetch or build its value from more
        than MAX_BYTES bytes. A `key` source whose entry is DEFLATE-compressed is held whole, once
        a get."""
        reads = fetched = built = 0
        held = set()
        for part, i, j in needed:
            span = part.length if part.data is None and part.crc is not None else j - i
            built += span
            if part.data is not None:
                continue
            src = self.sources[part.source]
            if src.kind == "url":
                reads += 1
                fetched += span
            elif src.kind == "key" and part.source not in held:
                kb = src.value.encode("utf-8")
                try:
                    entry = None if kb in FORMAT_KEYS else self._lookup(kb)
                except VzError:
                    entry = None  # the read reports it
                if entry is not None and entry.kind == "bytes" and entry.method == 8:
                    held.add(part.source)
                    fetched += max(entry.usize, entry.csize)
        if reads > MAX_READS:
            raise VzError("request", f"the get needs {reads} reads, more than {MAX_READS}")
        if fetched > MAX_BYTES or built > MAX_BYTES:
            raise VzError("request", f"the get needs more than {MAX_BYTES} bytes")

    def _read_source(self, idx, start, end):
        src = self.sources[idx]
        if src.kind == "data":
            if end > len(src.value):
                raise _res(f"data source {idx} has {len(src.value)} bytes, range needs {end}")
            return src.value[start:end]
        if src.kind == "key":
            kb = src.value.encode("utf-8")
            if kb in FORMAT_KEYS:
                raise _res(f"key source {idx} names a format entry")
            try:
                e = self._lookup(kb)
            except VzError as err:
                raise _res(f"key source {idx}: {err}") from err
            if e is None:
                raise _res(f"key source {idx} names a missing key")
            if e.kind != "bytes":
                raise _res(f"key source {idx} names a reference entry")
            try:
                self._check_body(e)
            except VzError as err:
                raise _res(f"key source {idx}: {err}") from err
            if e.usize < end:
                raise _res(f"key source {idx} value has {e.usize} bytes, range needs {end}")
            try:
                return self._bytes_value(e, start, end)
            except VzError as err:
                if err.cls == "body":
                    raise _res(f"key source {idx}: {err}") from err
                raise
        return self._read_url(idx, src, start, end)

    def _read_url(self, idx, src, start, end):
        if not urimod.is_uri_reference(src.value):
            raise _res(f"source {idx} url is not a valid URI reference")
        t = urimod.resolve(self.base_uri, src.value)
        scheme = (t.scheme or "").lower()
        if scheme == "file":
            return self._read_file(idx, src, t, start, end)
        if scheme in ("http", "https"):
            return httpfetch.http_read(t, start, end, src.size, src.etag, src.mnf, self.limit)
        raise _res(f"source {idx}: unsupported URL scheme {t.scheme!r}")

    def _read_file(self, idx, src, t, start, end):
        try:
            path = urimod.file_uri_to_path(t)
        except urimod.FileMappingError as e:
            raise _res(f"source {idx}: {e}") from e
        if src.etag is not None:
            raise _res(f"source {idx}: etag pin cannot be checked for a file: URL")
        try:
            fd = os.open(path, os.O_RDONLY | getattr(os, "O_BINARY", 0))
        except OSError as e:
            raise _res(f"source {idx}: cannot open {path!r}: {e}") from e
        try:
            st = os.fstat(fd)
            if stat.S_ISDIR(st.st_mode):
                raise _res(f"source {idx}: {path!r} is a directory")
            if src.size is not None and st.st_size != src.size:
                raise _res(f"source {idx}: size pin failed ({st.st_size} != {src.size})")
            if src.mnf is not None and st.st_mtime_ns // 1_000_000_000 > src.mnf:
                raise _res(f"source {idx}: modified_not_after pin failed")
            if stat.S_ISREG(st.st_mode) and st.st_size < end:
                raise _res(f"source {idx}: file has {st.st_size} bytes, range needs {end}")
            out = bytearray()
            while len(out) < end - start:
                chunk = _pread_at(fd, end - start - len(out), start + len(out))
                if not chunk:
                    raise _res(f"source {idx}: file is shorter than the range")
                out += chunk
            return bytes(out)
        except OSError as e:
            raise _res(f"source {idx}: read failed: {e}") from e
        finally:
            os.close(fd)
