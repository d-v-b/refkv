"""Writes synthetic PNM files to formats/pnm/fixtures/, covering the rules of the PNM profile
(formats/pnm/spec.md §8 <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#8-pnm-profile>):
PGM and PPM of both maxvals, every whitespace byte, comments (UTF-8 and not), a header longer than
the first read, chunking, bytes after the raster, and the inputs the profile rejects
(`pnm_reject_*`).

The headers are written here byte by byte, so that every byte is exactly what the case needs; two
files are written by Pillow, as real files are. formats/pnm/tests/test_pnm.py compares each accepted
file's zarrification with netpbmfile's and Pillow's readings of it.

Usage: uv run python formats/pnm/generators/write_fixtures.py
"""

from __future__ import annotations

import shutil
import sys
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

OUT = paths.of("pnm").fixtures


def values(count: int, maxval: int) -> bytes:
    """`count` samples, their values distinct from their neighbors', from 0 to the maxval."""
    v = (np.arange(count, dtype=np.int64) * 7919) % (maxval + 1)
    return v.astype(">u2" if maxval > 255 else "u1").tobytes()


def write(name: str, header: bytes, raster: bytes = b"", after: bytes = b"") -> None:
    (OUT / name).write_bytes(header + raster + after)


def accepted() -> None:
    write("pnm_p5_uint8.pgm", b"P5\n5 3\n255\n", values(15, 255))
    write("pnm_p5_uint16.pgm", b"P5\n5 3\n65535\n", values(15, 65535))
    write("pnm_p6_uint8.ppm", b"P6\n5 3\n255\n", values(45, 255))
    write("pnm_p6_uint16.ppm", b"P6\n5 3\n65535\n", values(45, 65535))
    write("pnm_one_pixel.pgm", b"P5 1 1 255\n", b"\x2a")
    # every whitespace byte, and zeros before a number
    write("pnm_whitespace.pgm", b"P5\t\x0b\x0c 0005\r\n 3 \n0255\r", values(15, 255))
    # comments before each number: one that is not UTF-8 (as Photoshop writes one), one that is, an
    # empty one, one a CR ends, and one after another comment
    write("pnm_comments.ppm", "P6\n#File written by a program¨ 4.0\n# a µm scale\n5 #".encode("latin-1")
          .replace(b"a \xb5m", "a µm".encode()) + b"\n3\n# ends in a CR\r# another # mark\n255\n", values(45, 255))
    # comments that touch the magic and each number: a comment's line end is the whitespace after it, so
    # the last one's ends the header
    write("pnm_comments_touching.pgm", b"P5#a\n5#b\n3#c\r255#d\n", values(15, 255))
    # the raster starts with a `#` and whitespace, which are its values
    write("pnm_raster_hash.pgm", b"P5\n4 1\n255\n", b"#\n \n")
    # only the first byte after the maxval ends the header: the CR, so that the LF is a value
    write("pnm_crlf_raster.pgm", b"P5\r\n3 1\r\n255\r", b"\n\x01\x02")
    # a header longer than the first read (65536 bytes), and one that ends on its last byte
    write("pnm_long_comment.pgm", b"P5\n#" + b"c" * 70000 + b"\n5 3\n255\n", values(15, 255))
    write("pnm_header_window.pgm", b"P5\n#" + b"c" * (65536 - 13) + b"\n5 3 255\n", values(15, 255))
    # the longest header, 2^20 bytes
    write("pnm_header_limit.pgm", b"P5\n#" + b"c" * ((1 << 20) - 13) + b"\n5 3 255\n", values(15, 255))
    # bytes after the raster that are no image: a line end, ones that only start as a magic does (cut, or
    # with another byte after its digit), and an image whose magic the 64 bytes that tell cut, after a raster that
    # the first read does not hold
    write("pnm_trailing_bytes.pgm", b"P5\n5 3\n255\n", values(15, 255), b"\n\0\0\0\0")
    write("pnm_trailing_magic_like.pgm", b"P5\n5 3\n255\n", values(15, 255), b"P5")
    write("pnm_trailing_word.pgm", b"P5\n5 3\n255\n", values(15, 255), b"\nP5x P8 ")
    write("pnm_trailing_far.pgm", b"P5\n300 220\n255\n", values(66000, 255), b"\n" * 62 + b"P5 1 1 255\n\0")
    # chunks of at most 2^20 bytes: rows of a gray image, and of a color one; an edge chunk padded with
    # zeros; and a row longer than a chunk
    write("pnm_chunk_rows.pgm", b"P5\n1000 1100\n255\n", values(1100000, 255))
    write("pnm_chunk_color.ppm", b"P6\n500 400\n65535\n", values(600000, 65535))
    write("pnm_chunk_edge.pgm", b"P5\n524289 1\n65535\n", values(524289, 65535))
    ramp = np.arange(12, dtype=np.uint8).reshape(3, 4)
    Image.fromarray(ramp).save(OUT / "pnm_pillow.pgm")
    Image.fromarray(np.stack([ramp, ramp + 20, ramp + 40], axis=-1)).save(OUT / "pnm_pillow.ppm")


def rejected() -> None:
    write("pnm_reject_p1.pnm", b"P1\n2 1\n0 1\n")
    write("pnm_reject_p2.pgm", b"P2\n2 1\n255\n0 1\n")
    write("pnm_reject_p3.ppm", b"P3\n1 1\n255\n0 1 2\n")
    write("pnm_reject_p4.pnm", b"P4\n2 1\n", b"\x40")
    write("pnm_reject_p7.pnm", b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 1\nMAXVAL 255\nENDHDR\n", b"\0")
    # a magic Netpbm has none of, which only the named profile reads
    write("pnm_reject_not_netpbm.pgm", b"P8 1 1 255\n", b"\0")
    for maxval in ("1", "79", "4095", "65536", "0"):
        write(f"pnm_reject_maxval_{maxval}.pgm", f"P5 1 1 {maxval}\n".encode(), b"\0\0")
    write("pnm_reject_maxval_huge.pgm", b"P5 1 1 " + b"9" * 30 + b"\n", b"\0")
    write("pnm_reject_width_zero.pgm", b"P5 0 0 7\n")  # the checks' order: the width first
    write("pnm_reject_height_zero.pgm", b"P5 1 0 7\n")  # then the height, before the maxval
    write("pnm_reject_width_sign.pgm", b"P5 -1 1 255\n", b"\0")
    write("pnm_reject_height_letters.pgm", b"P5 1 123456789012345678901234x 255\n", b"\0")
    write("pnm_reject_header_cut.pgm", b"P5 1 1 255")
    write("pnm_reject_comment_open.pgm", b"P5 1 1 # no line end ends it")
    write("pnm_reject_header_long.pgm", b"P5\n#" + b"c" * ((1 << 20) - 12) + b"\n1 1 255\n", b"\0")
    write("pnm_reject_raster_short.pgm", b"P5 2 2 255\n", b"\0\0\0")
    write("pnm_reject_raster_huge.ppm", b"P6 " + b"9" * 23 + b" " + b"9" * 23 + b" 65535\n", b"\0")
    write("pnm_reject_two_images.pgm", b"P5 1 1 255\n", b"\0", b"P5 1 1 255\n\0")
    # the most whitespace before the second image that leaves its magic in the 64 bytes that tell (Netpbm's
    # programs skip any; `pnm_trailing_far.pgm` has one more); and one after a raster that the first read
    # does not hold
    write("pnm_reject_two_images_apart.pgm", b"P5 1 1 255\n", b"\0", b"\n" * 61 + b"P5 1 1 255\n\0")
    write("pnm_reject_two_images_far.pgm", b"P5 300 220 255\n", values(66000, 255), b"P6#")
    write("pnm_reject_two_formats.ppm", b"P6 1 1 255\n", b"\0\1\2", b"P4 1 1\n\0")


if __name__ == "__main__":
    shutil.rmtree(OUT, ignore_errors=True)
    OUT.mkdir(parents=True)
    accepted()
    rejected()
    print(f"{len(list(OUT.iterdir()))} files in {OUT}")
