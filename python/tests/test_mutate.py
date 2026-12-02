"""tools/mutate.py's `names`: whether a file of a mutant's unit names a file beside it as a whole
name, so that the unit takes in the files its documents reach and no others."""

import mutate
import pytest

UTF16 = "utf-16-le"


@pytest.mark.parametrize(("data", "name", "expected"), [
    (b".%5C11.xlcf", "11.xlcf", True),  # after a separator written percent-encoded
    (b"/4.xlcf\0", "4.xlcf", True),
    ("\\4.xlcf".encode(UTF16), "4.xlcf", True),
    (b"4.xlcf", "4.xlcf", True),  # the whole data
    (b'4.xlcf"', "4.xlcf", True),  # at the start
    (b"x 4.xlcf", "4.xlcf", True),  # at the end
    (b"4.xlcf.bak", "4.xlcf", True),  # a dot may follow
    (b"14.xlcf", "4.xlcf", False),  # the end of another name
    (b"4.xlcf1", "4.xlcf", False),
    (b"_4.xlcf", "4.xlcf", False),
    (b"\0" + "14.xlcf".encode(UTF16), "4.xlcf", False),  # UTF-16LE at an odd offset, read in step
    (b"x.tif", "\ud800.tif", False),  # a name that cannot be encoded
])
def test_names(data, name, expected):
    assert mutate.names(data, name) is expected
