"""Inputs of the cases of formats/fits/tests/budgets.json that no fixture is: each public function
writes its file into the directory it is given and returns its path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`)."""

from pathlib import Path

import paths

# the default of the FITS profile's limit `fits.max_header`
# (rust/refkv-core/src/formats/fits/schema.json, `limits`)
MAX_HEADER = 1 << 24

# a FITS block, and a header card
BLOCK = 2880
CARD = 80


def long_header(directory: Path) -> Path:
    """fits_primary_uint8 with COMMENT cards before its END card, its header more than
    `fits.max_header`'s default of 2^24 bytes."""
    raw = paths.fixture("fits/fits_primary_uint8.fits").read_bytes()
    cards = [raw[i : i + CARD] for i in range(0, BLOCK, CARD)]
    end = next(i for i, c in enumerate(cards) if c.startswith(b"END     "))
    comments = (MAX_HEADER // CARD + 1) * [b"COMMENT".ljust(CARD)]
    header = b"".join(cards[:end] + comments + [cards[end]])
    header += b" " * (-len(header) % BLOCK)
    path = directory / "f.fits"
    path.write_bytes(header + raw[BLOCK:])
    return path
