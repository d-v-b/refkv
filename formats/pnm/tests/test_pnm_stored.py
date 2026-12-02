"""The stored arrays of the PNM fixtures (spec/stored-array.md §7
<https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#7-the-formats>), compared with
netpbmfile, or with Pillow for the files netpbmfile does not read (test_pnm.py). Every accepted
file has one description, and of it:

- its key is the header up to the reader's raster, and its declarations are the magic and the digits
  of the maxval;
- its shape is the reader's, which gives a color image's samples last, and its axes say that the
  header gives the width first;
- its sample size is the reader's data type's, its grid one unit of the whole array, and its chain
  empty;
- its one row's bytes, read big-endian, are the reader's samples.

No PNM array lacks a grid or falls back to `source`: the profile's checks (formats/pnm/spec.md §8.2
<https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#82-checks>) refuse a file whose raster is
not whole."""

import re

import numpy as np
import pytest
from described import described
from test_pnm import BY_PILLOW, FILES, by_netpbmfile, by_pillow

from refkv.ir.stored import Each, ElementPlace


def read(path):
    """(the raster's offset, the samples) as a reader gives them."""
    if path.name in BY_PILLOW:
        samples = by_pillow(path)
        assert samples is not None
        # Pillow gives no offset: the raster is the file's last bytes
        return path.stat().st_size - samples.nbytes, samples
    _, offset, samples = by_netpbmfile(path)
    return offset, samples


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_matches_the_readers(path):
    offset, samples = read(path)
    d = described(path)
    (a,) = d.stored.arrays
    assert (a.path, d.at(a.element)) == ("header", (None, 0, offset))
    maxval = b"255" if samples.dtype == np.uint8 else b"65535"
    magic, digits = (d.place(p) for p in a.declarations)
    assert magic == path.read_bytes()[:2]
    assert digits.lstrip(b"0") == maxval
    # the maxval's digits are the header's last, before the delimiter and a comment that touches them
    (where,) = [p.range for p in a.declarations[1:] if isinstance(p, ElementPlace)]
    assert where is not None
    assert re.fullmatch(rb"(#[^\r\n]*)?\s", path.read_bytes()[sum(where):offset])
    assert a.shape == samples.shape
    assert a.axes == ((1, 0) if samples.ndim == 2 else (1, 0, 2))
    assert a.item_bits == 8 * samples.dtype.itemsize
    assert a.grid is not None
    assert [(type(g), g.length) for g in a.grid.axes if isinstance(g, Each)] == [(Each, n) for n in samples.shape]
    (chain,) = a.chains
    assert d.stored.chains[chain] == ()
    (row,) = d.rows[0]
    assert np.array_equal(np.frombuffer(d.unit(row), samples.dtype.newbyteorder(">")).reshape(samples.shape), samples)


def test_the_fixtures_reach_every_case():
    """Gray and color, of both sample sizes."""
    assert {(len(read(p)[1].shape), read(p)[1].dtype.itemsize) for p in FILES} == {(2, 1), (2, 2), (3, 1), (3, 2)}
    assert {p.name for p in FILES} >= BY_PILLOW
