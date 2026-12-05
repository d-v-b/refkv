"""refkv's drop-in for VirtualiZarr's ENVIParser (`refkv.formats.envi.virtualizarr_parser`), as
`refkv.experimental_virtualizarr.ENVIParser`. conformance/virtualizarr compares it with
VirtualiZarr's own on more files."""

import gzip
from typing import Any

import numpy as np
import pytest
import virtualizarr.parsers
import zarr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore

from refkv.experimental_virtualizarr import ENVIParser
from refkv.zarrify import Rejected


@pytest.fixture
def registry():
    return ObjectStoreRegistry({"file://": LocalStore(prefix="/")})


def raster(directory, interleave="bsq", compression=0, offset=0, order=0):
    """An ENVI raster of 2 bands of 3 lines of 4 samples, `offset` bytes after the start of its data
    file `e.img`, in byte order `order`, beside its header `e.hdr`; the data file's URL."""
    data = bytes(offset) + np.arange(24, dtype=">i2" if order else "<i2").tobytes()
    (directory / "e.img").write_bytes(gzip.compress(data) if compression else data)
    (directory / "e.hdr").write_text(
        f"ENVI\nsamples = 4\nlines = 3\nbands = 2\nheader offset = {offset}\nfile type = ENVI Standard\n"
        f"data type = 2\ninterleave = {interleave}\nbyte order = {order}\nfile compression = {compression}\n")
    return (directory / "e.img").as_uri()


def test_envi_parser(tmp_path, registry):
    """The drop-in presents a raster as VirtualiZarr's ENVIParser does, given the same options: its
    array's name, shape, chunk grid, chunks' byte ranges and values, for each interleave, with a
    chunk per index of the file's outermost axis or one for the whole array, its header found beside
    the data file or named by `header_url`, after a header offset or not, in either byte order; a
    false option of another type than bool as False; and a gzip file as one chunk either way."""
    for interleave, offset, order in (("bsq", 0, 0), ("bil", 0, 0), ("bip", 0, 0), ("bil", 7, 1)):
        url = raster(tmp_path, interleave, offset=offset, order=order)
        combinations: list[dict[str, Any]] = [{}, {"split_chunks_along_outer_axis": False},
                                              {"split_chunks_along_outer_axis": 0},
                                              {"header_url": (tmp_path / "e.hdr").as_uri()}]
        for options in combinations:
            ours = ENVIParser(**options)(url, registry)
            theirs = virtualizarr.parsers.ENVIParser(**options)(url, registry)
            [(name, x)] = ours._group.arrays.items()
            [(their_name, y)] = theirs._group.arrays.items()
            assert name == their_name, options
            assert (x.metadata.shape, x.metadata.chunk_grid) == (y.metadata.shape, y.metadata.chunk_grid), options
            assert x.manifest.dict() == y.manifest.dict(), (interleave, options)
            mine, their = (np.asarray(zarr.open_array(s, path=name, mode="r", zarr_format=3)[...])
                           for s in (ours, theirs))
            np.testing.assert_array_equal(mine, their, strict=True)
    url = raster(tmp_path, compression=1)
    for split in (True, False):
        ours = ENVIParser(split_chunks_along_outer_axis=split)(url, registry)
        [array] = ours._group.arrays.values()
        assert array.manifest.shape_chunk_grid == (1, 1, 1)
        values = np.asarray(zarr.open_array(ours, path="e", mode="r", zarr_format=3)[...])
        np.testing.assert_array_equal(values.ravel(), np.arange(24, dtype="<i2"), strict=True)


def test_envi_parser_without_a_header_raises(tmp_path, registry):
    (tmp_path / "e.img").write_bytes(bytes(24))
    with pytest.raises(Rejected, match="no ENVI header beside it"):
        ENVIParser()((tmp_path / "e.img").as_uri(), registry)


@pytest.mark.parametrize("spelling", ["another directory", "percent-escapes", "dot segment", "a directory",
                                      "the data file's directory", "a subdirectory"])
def test_envi_parser_with_a_header_in_another_directory_raises(tmp_path, registry, spelling):
    """refkv finds a raster's data file beside its header, so a header elsewhere does not reach it,
    nor one whose URL spells the data file's directory otherwise than the data file's URL does, which
    the read's scope would not take; nor does a header that is a directory, nor a data file URL that
    names the header's directory or a file below it."""
    directory = tmp_path / "my dir"
    directory.mkdir()
    url = raster(directory)
    header = (directory / "e.hdr").as_uri()
    if spelling == "another directory":
        (directory / "headers").mkdir()
        (directory / "e.hdr").rename(directory / "headers" / "e.hdr")
        header = (directory / "headers" / "e.hdr").as_uri()
    elif spelling == "percent-escapes":
        header = header.replace("my%20dir", "my dir")
    elif spelling == "dot segment":
        header = header.replace("/e.hdr", "/./e.hdr")
    elif spelling == "a directory":
        header = directory.as_uri()
    elif spelling == "the data file's directory":
        url = f"{directory.as_uri()}/"
    else:
        (directory / "sub").mkdir()
        url = (directory / "sub" / "e.img").as_uri()
        (directory / "e.img").rename(directory / "sub" / "e.img")
    with pytest.raises(Rejected, match="refkv finds an ENVI raster's data file beside its header"):
        ENVIParser(header_url=header)(url, registry)
