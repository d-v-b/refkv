# /// script
# requires-python = ">=3.12"
# dependencies = ["refkv", "tifffile", "numpy"]
#
# [tool.uv.sources]
# refkv = { git = "https://github.com/d-v-b/refkv", subdirectory = "python" }
# ///
"""A stack of TIFF files as one multi-page TIFF file, saved as a vzip sidecar beside them.

The sidecar holds one key, `stack.tif`, whose value is a reference: a classic TIFF header
and one new IFD per input page (literal bytes, a `data` source), then every page's strips
or tiles as ranges of the file they are in. Reading the key gives a byte-exact TIFF file,
which tifffile or any TIFF reader opens; no pixel is copied or decoded, and nothing of it
is Zarr. Each page keeps its own compression, tiling and tags.

Run with `uv run docs/examples/tiff_concat.py [DIR]`. Without DIR, it first writes a
synthetic stack of 24 TIFFs to ./tiff_concat/, in four codings. It saves DIR/stack.vzip,
reads `stack.tif` back with refkv, allowing it to read the files of DIR, and checks
every page against tifffile.
"""

import io
import sys
from pathlib import Path
from typing import Any, Literal

import numpy as np
import tifffile

import refkv
from refkv.formats.tiff.write import Entry, entry, head
from refkv.policy import MAX_READS
from refkv.uri import path_reference

# offset tags, by the tag of their byte counts: rewritten to the new file's offsets
OFFSETS = {273: 279, 324: 325}  # StripOffsets, TileOffsets
# tags that point at other structures of the file they came from, which the new file does not
# have: left out (SubIFDs, Exif, GPS and Interoperability IFDs, FreeOffsets and FreeByteCounts)
DROPPED = {330, 34665, 34853, 40965, 288, 289}
# tags that point at a page's data in a way this example does not rewrite: refused
REFUSED = {513: "an old-style JPEG page (JPEGInterchangeFormat)"}
SIZES = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1, 7: 1, 8: 2, 9: 4, 10: 8, 11: 4, 12: 8, 13: 4}
LIMIT = 2**32  # the size of a classic TIFF file, whose offsets are 32-bit


def synthetic_stack(directory: Path, planes: int = 24) -> None:
    """Write `planes` 256 x 256 uint16 TIFFs, slices of a ball, in turn: strips, zlib strips,
    tiles and zlib tiles."""
    directory.mkdir(exist_ok=True)
    y, x = np.mgrid[-128:128, -128:128]
    tiles = {"tile": (128, 128)}
    codings: list[dict[str, Any]] = [{}, {"compression": "zlib"}, tiles, {**tiles, "compression": "zlib"}]
    for z in range(planes):
        r2 = x**2 + y**2 + ((z - planes / 2) * 10) ** 2
        plane = (60000 * np.exp(-r2 / 2 / 60**2)).astype(np.uint16)
        tifffile.imwrite(directory / f"z{z:03}.tif", plane, photometric="minisblack", **codings[z % 4])


def read_pages(paths: list[Path]) -> tuple[str, list[tuple[int, list, int, list[tuple[int, int]]]]]:
    """The byte order of the inputs, and each page of them in order: (input, [(tag, type,
    count, value bytes)], offset tag, [(offset, length)] of its strips or tiles). Reads the
    inputs' IFDs, not their pixels."""
    order, pages = None, []
    for i, path in enumerate(paths):
        with tifffile.TiffFile(path) as tf:
            if tf.is_bigtiff:
                raise ValueError(f"{path.name}: a BigTIFF file, which a classic TIFF cannot hold")
            if order not in (None, tf.byteorder):
                raise ValueError(f"{path.name}: byte order {tf.byteorder!r}, not the first file's {order!r}")
            order, fh = tf.byteorder, tf.filehandle
            for n, page in enumerate(tf.pages):
                assert isinstance(page, tifffile.TiffPage)  # a page, not a frame: tifffile's default
                tags, data = [], None
                for tag in page.tags:
                    if tag.code in REFUSED:
                        raise ValueError(f"{path.name}, page {n}: {REFUSED[tag.code]}")
                    if tag.code in DROPPED or tag.code in OFFSETS.values():
                        continue
                    if tag.code in OFFSETS:
                        counts = page.tags[OFFSETS[tag.code]].value
                        data = (tag.code, list(zip(tag.value, counts, strict=True)))
                        continue
                    fh.seek(tag.valueoffset)  # the value's bytes as stored, inline or not
                    tags.append((tag.code, tag.dtype, tag.count, fh.read(tag.count * SIZES[tag.dtype])))
                if data is None:
                    raise ValueError(f"{path.name}, page {n}: no strips or tiles")
                pages.append((i, tags, *data))
    if order is None:
        raise ValueError("no TIFF files to concatenate")
    return order, pages


def concat(paths: list[Path]) -> refkv.ReferenceStore:
    """A store of one key, `stack.tif`: the pages of `paths`, in order, as one classic TIFF.

    Raises ValueError for a BigTIFF input, inputs of different byte orders, a page without
    strips or tiles, an old-style JPEG page, a tag whose value its file cuts short, a stack of
    4 GiB or more, or more files than a reader with the default policy reads for one value.
    """
    if len(paths) > MAX_READS:
        raise ValueError(f"{len(paths)} files: reading the stack reads each of them, and a reader "
                         f"with the default policy makes at most {MAX_READS} reads for one value")
    order, pages = read_pages(paths)
    bo: Literal["<", ">"] = "<" if order == "<" else ">"

    def ifds(offsets: list[list[int]]) -> list[list[Entry]]:
        """Each page's IFD entries, its offset and byte-count tables included, page k's strips or
        tiles at `offsets[k]`."""
        return [[*tags, entry(code, 4, offsets[k], bo), entry(OFFSETS[code], 4, [n for _, n in parts], bo)]
                for k, (_, tags, code, parts) in enumerate(pages)]

    # the header and the IFDs, each followed by its values that are not inline, then every strip
    # or tile; the IFDs' length does not depend on the offsets in them
    at = len(head(ifds([[0] * len(parts) for *_, parts in pages]), bo))
    if at + sum(length for *_, parts in pages for _, length in parts) >= LIMIT:
        raise ValueError("the stack is 4 GiB or more, which a classic TIFF cannot hold")

    ranges: list[list[int]] = []  # [input, offset, length], in the new file's order
    offsets: list[list[int]] = []
    cursor = at  # where the next strip or tile goes: after the IFDs
    for i, _, _, parts in pages:
        offsets.append([])
        for offset, length in parts:
            offsets[-1].append(cursor if length else 0)
            cursor += length
            if not length:
                continue
            if ranges and ranges[-1][0] == i and ranges[-1][1] + ranges[-1][2] == offset:
                ranges[-1][2] += length  # the next bytes of the same file: one range
            else:
                ranges.append([i, offset, length])
    data = head(ifds(offsets), bo)

    sources = [refkv.Source(url=path_reference(str(p)), size=p.stat().st_size) for p in paths]
    sources.append(refkv.Source(data=data))
    value = refkv.Concat((refkv.Range(source=len(paths), offset=0, length=len(data)),
                          *(refkv.Range(source=i, offset=o, length=n) for i, o, n in ranges)))
    return refkv.ReferenceStore({"stack.tif": value}, sources)


def main(directory: Path) -> None:
    directory = directory.resolve()
    paths = sorted(directory.glob("*.tif"))
    sidecar = directory / "stack.vzip"
    print(concat(paths).save_vzip(sidecar, relative_to=path_reference(str(directory)) + "/"))

    policy = refkv.Policy(prefixes=(directory.as_uri() + "/",))
    data = refkv.open(str(sidecar), policy=policy).get("stack.tif")
    assert data is not None
    with tifffile.TiffFile(io.BytesIO(data)) as tf:
        print(f"stack.tif: {len(data):,} bytes, {len(tf.pages)} pages")
        planes = [page.asarray() for page in tf.pages]
    expected = []
    for p in paths:
        with tifffile.TiffFile(p) as tf:
            expected += [page.asarray() for page in tf.pages]
    assert len(planes) == len(expected)
    for z, (got, want) in enumerate(zip(planes, expected, strict=True)):
        assert np.array_equal(got, want), z
    print(f"all {len(planes)} pages match their files")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        directory = Path(sys.argv[1])
    else:
        directory = Path("tiff_concat")
        synthetic_stack(directory)
    main(directory)
