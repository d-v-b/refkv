"""Low-level archive crafting helpers for tests (allows building invalid archives)."""

import struct
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from vzip_impl import pb


def deflate(b):
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    return c.compress(b) + c.flush()


class E:
    def __init__(self, name, body=b"", method=0, usize=None, csize=None, extra=b"", flags=0x0800,
                 offset=None, cd_name=None, local_extra=b""):
        self.name = name.encode() if isinstance(name, str) else name
        self.body = body
        self.method = method
        self.usize = len(body) if usize is None else usize
        self.csize = len(body) if csize is None else csize
        self.extra = extra
        self.flags = flags
        self.offset = offset
        self.cd_name = cd_name
        self.local_extra = local_extra


def ref_extra(payload, rid=0x7A76):
    return struct.pack("<HH", rid, len(payload)) + payload


def range_payload(source=0, offset=0, length=0, data=None):
    return pb.encode_range(source, offset, length, data)


def cd_rec(e, off):
    name = e.cd_name if e.cd_name is not None else e.name
    o = off if e.offset is None else e.offset
    return struct.pack("<IHHHHHHIIIHHHHHII", 0x02014B50, 20, 20, e.flags, e.method, 0, 0x21,
                       zlib.crc32(e.body), e.csize, e.usize, len(name), len(e.extra), 0, 0, 0, 0,
                       o) + name + e.extra


def build(entries, sources_pb=b"", sources_body=None, index_pb=None, index_body=None,
          magic=b"vzip/0", comment=None, cd_override=None, cd_extra=b"", eocd_counts=None,
          cd_sort=False, zip64=True):
    """Assemble an archive. Entries are written in order, then sources, then index, then CD, then
    (unless `zip64` is false) the zip64 end record and its locator, then the end record, whose
    counts, size and offset are all ones with the zip64 records and the actual values without."""
    out = bytearray()
    recs = []
    for e in entries:
        off = len(out)
        out += struct.pack("<IHHHHHIIIHH", 0x04034B50, 20, e.flags, e.method, 0, 0x21,
                           zlib.crc32(e.body), e.csize, e.usize, len(e.name), len(e.local_extra)) \
            + e.name + e.local_extra + e.body
        recs.append((e, off))
    sb = deflate(sources_pb) if sources_body is None else sources_body
    se = E("__vz__/sources", sb, 8, usize=len(sources_pb))
    soff = len(out)
    out += struct.pack("<IHHHHHIIIHH", 0x04034B50, 20, 0x800, 8, 0, 0x21, 0, len(sb), len(sources_pb),
                       len(se.name), 0) + se.name + sb
    s_body_off = soff + 30 + len(se.name)
    fmt = [(se, soff)]
    idx_info = None
    if index_pb is not None or index_body is not None:
        ib = deflate(index_pb) if index_body is None else index_body
        ie = E("__vz__/index", ib, 8, usize=len(index_pb or b""))
        ioff = len(out)
        out += struct.pack("<IHHHHHIIIHH", 0x04034B50, 20, 0x800, 8, 0, 0x21, 0, len(ib), ie.usize,
                           len(ie.name), 0) + ie.name + ib
        idx_info = (ioff + 30 + len(ie.name), len(ib))
        fmt.append((ie, ioff))
    cd_off = len(out)
    body = recs
    if cd_sort:
        body = sorted(recs, key=lambda r: r[0].cd_name or r[0].name)
    if cd_override is not None:
        cd = cd_override
    else:
        cd = b"".join(cd_rec(e, o) for e, o in body) + b"".join(cd_rec(e, o) for e, o in fmt) + cd_extra
    out += cd
    if comment is None:
        comment = magic + struct.pack("<QQ", s_body_off, len(sb))
        if idx_info:
            comment += struct.pack("<QQ", *idx_info)
    n = len(recs) + len(fmt)
    if zip64:
        z = len(out)
        out += struct.pack("<IQHHIIQQQQ", 0x06064B50, 44, 45, 45, 0, 0, n, n, len(cd), cd_off)
        out += struct.pack("<IIQI", 0x07064B50, 0, z, 1)
        n, cd_size, cd_off = 0xFFFF, 0xFFFFFFFF, 0xFFFFFFFF
    else:
        cd_size = len(cd)
    n = n if eocd_counts is None else eocd_counts
    out += struct.pack("<IHHHHIIH", 0x06054B50, 0, 0, n, n, cd_size, cd_off, len(comment)) + comment
    return bytes(out)

