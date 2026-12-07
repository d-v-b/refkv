"""Inputs of the GRIB budget tests (python/tests/ir/test_format_budgets.py) that no fixture is: each
function writes its files into the directory it is given and returns the GRIB file's path (`limits`
and their inputs past a limit's default, `past`); the private ones are their helpers."""

import math
import struct
from pathlib import Path

import paths

# the defaults of the GRIB profile's limits these inputs pass
# (rust/refkv-core/src/formats/grib/schema.json, `limits`)
MAX_INDEX = 1 << 24
MAX_SECTION = 1 << 20
MAX_PARALLELS = 8192

# a line of a NOAA index that lists a message at offset 0
LINE = "1:0:d=2026102900:X:surface:anl:\n"


def indexed(directory: Path) -> Path:
    """grib_simple's message, with a NOAA index beside it that lists its offset (formats/grib/spec.md
    §8.2 <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#82-finding-the-messages>)."""
    path = directory / "f.grib2"
    path.write_bytes(paths.fixture("grib/grib_simple.grib2").read_bytes())
    (directory / "f.grib2.idx").write_text(LINE)
    return path


def long_index(directory: Path) -> Path:
    """`indexed`'s message, with a NOAA index beside it that lists its offset on each of its lines,
    more than `grib.max_index`'s default of 2^24 bytes of them."""
    path = indexed(directory)
    (directory / "f.grib2.idx").write_text(LINE * (MAX_INDEX // len(LINE) + 1))
    return path


def _sections(message: bytes) -> dict[int, tuple[int, int]]:
    """The offset and length of each section of a GRIB message, by its number."""
    sections, at = {}, 16
    while at < len(message) - 4:
        n = struct.unpack(">I", message[at : at + 4])[0]
        sections[message[at + 4]] = (at, n)
        at += n
    return sections


def long_local_section(directory: Path) -> Path:
    """grib_simple's message with a local use section (2) of zeros after its section 1, longer than
    `grib.max_section`'s default of 2^20 octets."""
    simple = paths.fixture("grib/grib_simple.grib2").read_bytes()
    one = sum(_sections(simple)[1])
    local = struct.pack(">IB", MAX_SECTION + 1, 2) + bytes(MAX_SECTION + 1 - 5)
    out = bytearray(simple[:one] + local + simple[one:])
    out[8:16] = struct.pack(">Q", len(out))
    path = directory / "f.grib2"
    path.write_bytes(bytes(out))
    return path


def _gaussian_latitude(n: int, k: int) -> float:
    """The latitude, in degrees, of the row `k` (from the north) of the Gaussian grid of `n` parallels
    between a pole and the equator: a zero of the Legendre polynomial of degree `2n`, by Newton's
    method from its asymptotic estimate, as the profile computes it (formats/grib/spec.md §4
    <https://github.com/d-v-b/refkv/blob/main/formats/grib/spec.md#4-georeferencing>)."""
    degree = 2 * n
    x = math.cos(math.pi * (k + 0.75) / (degree + 0.5))
    for _ in range(8):
        before, p = 1.0, x
        for j in range(2, degree + 1):
            before, p = p, ((2 * j - 1) * x * p - (j - 1) * before) / j
        x -= p / (degree * (before - x * p) / (1 - x * x))
    return math.degrees(math.asin(x))


def many_parallels(directory: Path) -> Path:
    """grib_gaussian's message (its 16 rows, from the north) as the first rows of a Gaussian grid of
    more parallels than `grib.max_parallels`' default of 8192, its first latitude that grid's first
    row's."""
    gaussian = paths.fixture("grib/grib_gaussian.grib2").read_bytes()
    at, _ = _sections(gaussian)[3]
    n = MAX_PARALLELS + 1
    out = bytearray(gaussian)
    # template 3.40's N, at octet 68 of the section, and La1, in 10^-6 degree, at octet 47
    out[at + 67 : at + 71] = struct.pack(">I", n)
    out[at + 46 : at + 50] = struct.pack(">I", round(_gaussian_latitude(n, 0) * 1e6))
    path = directory / "f.grib2"
    path.write_bytes(bytes(out))
    return path
