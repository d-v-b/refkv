"""The start of a TIFF file that `refkv.formats.tiff.write` writes, read back by tifffile, the
reference reader: in both byte orders, classic and BigTIFF, the IFDs of several pages, with values
in their entries and after them, followed by the strips they point at. Then one test for each
error."""

import io
from typing import Any, cast, override

import numpy as np
import pytest
import tifffile

from refkv.formats.tiff.write import Entry, entry, head

DESCRIPTIONS = ["a", "a page of a TIFF file whose description does not fit in an entry!!"]  # 67 bytes with its NUL: odd


def pages(order, offsets, planes, big=False):
    """Each plane's IFD: one strip each, uint16 (LONG8 offsets in a BigTIFF), a resolution (a
    RATIONAL, inline only in a BigTIFF), a private tag of two SRATIONALs (never inline), a
    description that fits in the entry for one page and not the other, and a Software tag twice."""
    return [[entry(256, 3, [plane.shape[1]], order), entry(257, 4, [plane.shape[0]], order),
             entry(258, 3, [16], order), entry(259, 3, [1], order), entry(262, 3, [1], order),
             entry(270, 2, DESCRIPTIONS[k % 2].encode() + b"\0", order),
             entry(273, 16 if big else 4, [offsets[k]], order), entry(278, 3, [plane.shape[0]], order),
             entry(279, 4, [plane.nbytes], order), entry(282, 5, [300, 1], order),
             entry(305, 2, b"one\0", order), entry(305, 2, b"two\0", order),
             entry(65000, 10, [-1, 2, 3, -4], order)][::-1]  # given out of order
            for k, plane in enumerate(planes)]


@pytest.mark.parametrize("big", [False, True])
@pytest.mark.parametrize("order", ["<", ">"])
@pytest.mark.parametrize("n", [1, 3])
def test_a_tiff_head_reads_back(order, big, n):
    """`head`, then each plane's bytes: tifffile reads each page's plane and tags back, every value
    after an IFD starts on a word boundary, and the head's length does not depend on the offsets in
    it."""
    rng = np.random.default_rng(n)
    planes = [rng.integers(0, 60000, (5 + k, 7), dtype=np.uint16).astype(f"{order}u2") for k in range(n)]
    start = len(head(pages(order, [0] * n, planes, big), order, big))
    offsets = [start + sum(p.nbytes for p in planes[:k]) for k in range(n)]
    data = head(pages(order, offsets, planes, big), order, big)
    assert len(data) == start
    with tifffile.TiffFile(io.BytesIO(data + b"".join(p.tobytes() for p in planes))) as tf:
        assert (tf.is_bigtiff, tf.byteorder, len(tf.pages)) == (big, order, n)
        for k, (page, plane) in enumerate(zip(tf.pages, planes, strict=True)):
            assert isinstance(page, tifffile.TiffPage)
            assert np.array_equal(page.asarray(), plane)
            assert page.tags["ImageDescription"].value == DESCRIPTIONS[k % 2]
            assert page.tags["XResolution"].value == (300, 1)
            assert [t.value for t in page.tags if t.code == 305] == ["two", "one"]  # in the order given
            assert page.tags[65000].value == (-1, 2, 3, -4)
            assert [t.code for t in page.tags] == sorted(t.code for t in page.tags)
            after = [t.valueoffset for t in page.tags if t.valuebytecount > (8 if big else 4)]
            assert len(after) >= 1 + (not big)
            assert all(o % 2 == 0 for o in after)


def test_entry_packs_values():
    """`entry` packs numbers in the byte order, a rational's as pairs, keeps a byte type's bytes, and
    makes an entry of count 0 of no values."""
    assert entry(256, 3, [1, 2], ">") == (256, 3, 2, b"\0\1\0\2")
    assert entry(282, 5, [3, 4], "<") == (282, 5, 1, b"\3\0\0\0\4\0\0\0")
    assert entry(270, 2, b"ab\0", "<") == (270, 2, 3, b"ab\0")
    assert entry(270, 7, bytearray(b"ab"), "<") == (270, 7, 2, b"ab")
    assert entry(270, 7, memoryview(np.array([1, 2], "<u2")), "<") == (270, 7, 4, b"\1\0\2\0")
    assert entry(65000, 10, [-1, 2], ">") == (65000, 10, 1, b"\xff\xff\xff\xff\0\0\0\2")
    assert entry(65000, 11, [1.5], "<") == (65000, 11, 1, b"\0\0\xc0\x3f")
    assert entry(65000, 12, [1.5], ">") == (65000, 12, 1, b"\x3f\xf8" + b"\0" * 6)
    assert entry(273, 16, [2**40], "<") == (273, 16, 1, (2**40).to_bytes(8, "little"))
    assert entry(273, 4, [], "<") == (273, 4, 0, b"")  # a page of no strips


def test_head_rejects_a_byte_order():
    with pytest.raises(ValueError, match="byte order"):
        head([[entry(256, 3, [1], "<")]], cast("Any", "II"))


def test_head_rejects_no_pages():
    with pytest.raises(ValueError, match="at least one IFD"):
        head([], "<")


def test_head_rejects_a_page_of_no_entries():
    with pytest.raises(ValueError, match="at least one entry"):
        head([[]], "<")


def test_head_rejects_a_tag_no_entry_holds():
    with pytest.raises(ValueError, match="a tag is 0 to 65535"):
        head([[(70000, 3, 1, b"\0\0")]], "<")


def test_head_rejects_a_count_its_field_cannot_hold():
    with pytest.raises(ValueError, match="which its field cannot hold"):
        head([[(270, 7, 2**32, b"")]], "<")


def test_head_rejects_more_entries_than_a_classic_ifd_holds():
    with pytest.raises(ValueError, match="more than its entry count can hold"):
        head([[(256, 3, 1, b"\0\0")] * 65536], "<")


def test_head_rejects_an_unknown_type():
    with pytest.raises(ValueError, match="no TIFF field type 14"):
        head([[(256, 14, 1, b"\0\0")]], "<")


def test_head_rejects_a_bigtiff_type_in_a_classic_tiff():
    with pytest.raises(ValueError, match="BigTIFF's"):
        head([[entry(273, 16, [8], "<")]], "<")


def test_head_rejects_a_value_of_the_wrong_length():
    with pytest.raises(ValueError, match="are 4 bytes, not 2"):
        head([[(256, 3, 2, b"\0\0")]], "<")


class _Huge(bytes):
    """Bytes that claim almost 4 GiB: a value that makes a classic head too long, without the memory."""

    @override
    def __len__(self):
        return 2**32 - 1


def test_head_rejects_a_classic_head_of_4_gib():
    with pytest.raises(ValueError, match="which a classic TIFF cannot hold"):
        head([[cast("Entry", (270, 7, 2**32 - 1, _Huge()))]], "<")


def test_head_takes_any_buffer():
    """A value that is another buffer gives the bytes it holds, not as many as its len()."""
    value = np.array([8, 8], "<u2")
    assert head([[(258, 3, 2, cast("bytes", memoryview(value)))]], "<") == head([[(258, 3, 2, value.tobytes())]], "<")


def test_head_rejects_a_tag_that_is_no_integer():
    with pytest.raises(ValueError, match="not an integer"):  # before entries are sorted by tag
        head([[(cast("int", None), 3, 1, b"\1\0"), (257, 3, 1, b"\1\0")]], "<")


def test_head_rejects_a_value_of_objects():
    with pytest.raises(ValueError, match="a value of objects"):
        head([[(65000, 7, 8, cast("bytes", np.array([object()], dtype=object)))]], "<")


def test_head_rejects_a_count_that_is_no_integer():
    with pytest.raises(ValueError, match="not an integer"):
        head([[(256, 3, cast("int", 1.0), b"\1\0")]], "<")


def test_head_rejects_a_value_that_is_no_buffer():
    with pytest.raises(ValueError, match="not bytes"):
        head([[(270, 2, 3, cast("bytes", "ab\0"))]], "<")


def test_entry_rejects_an_unknown_type():
    with pytest.raises(ValueError, match="no TIFF field type 14"):
        entry(256, 14, [1], "<")


def test_entry_rejects_a_byte_order():
    with pytest.raises(ValueError, match="byte order"):
        entry(256, 3, [1], cast("Any", "@"))


def test_entry_rejects_a_tag_that_is_no_integer():
    with pytest.raises(ValueError, match="not an integer"):
        entry(cast("int", 256.5), 3, [1], "<")


def test_entry_rejects_a_type_that_is_no_integer():
    with pytest.raises(ValueError, match="not an integer"):
        entry(256, cast("int", 3.0), [1], "<")


def test_entry_rejects_a_tag_no_entry_holds():
    with pytest.raises(ValueError, match="a tag is 0 to 65535"):
        entry(70000, 3, [1], "<")


def test_entry_rejects_a_value_its_type_cannot_hold():
    with pytest.raises(ValueError, match="cannot hold"):
        entry(256, 3, [70000], "<")


def test_entry_rejects_bytes_for_a_wide_type():
    with pytest.raises(ValueError, match="wider than a byte"):
        entry(256, 3, b"\0\1", "<")


def test_entry_rejects_a_rational_of_an_odd_number_of_numbers():
    with pytest.raises(ValueError, match="odd number"):
        entry(282, 5, [300], "<")
