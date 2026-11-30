"""Checks the browser DICOM zarrifier's output against pydicom.

The browser zarrifies DICOM with the Rust core (wasm32), whose archives reference the whole file
under `refkv_source`, which must read as the file byte for byte (spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>).

Each fixtures/dicom/*.dcm (or, given as arguments, other DICOM files
or http(s) URLs) is served over local HTTP and zarrified by
js/conformance/zarrify.ts (the browser code, run under Node). The whole
array is then read through the reference reader (python/src/refkv) and zarr-python,
and must equal what pydicom reads from the file: its pixel_array for native
pixel data, and for encapsulated pixel data its frames (pydicom's
generate_frames) decoded by imagecodecs (lossless JPEG by libjpeg-turbo), with
the color space that the Photometric Interpretation names. Whole-slide tiles are assembled into the
total pixel matrix. `dicom_reject_*` files must be rejected.

Usage: uv run python js/test/dicom/verify.py [<file or URL> ...]
"""

from __future__ import annotations

import io
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path
from urllib.parse import unquote, urlsplit

import imagecodecs
import numpy as np
import pydicom
import pydicom.config
import zarr
from pydicom.encaps import generate_frames

import refkv.zarr
from refkv._narrow import ndarray

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))  # js/test, for verify_common
from verify_common import LOOPBACK_SOURCES, metadata_v3, source_problems

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

sys.path.insert(0, str(paths.VZIP_CONFORMANCE))
from http_server import Server

WHOLE_SLIDE = "1.2.840.10008.5.1.4.1.1.77.1.6"
NATIVE = {"1.2.840.10008.1.2", "1.2.840.10008.1.2.1", "1.2.840.10008.1.2.2"}
LOSSLESS = {"1.2.840.10008.1.2.4.57", "1.2.840.10008.1.2.4.70"}
RLE = "1.2.840.10008.1.2.5"
JPEGLS = {"1.2.840.10008.1.2.4.80", "1.2.840.10008.1.2.4.81"}
HTJ2K = {"1.2.840.10008.1.2.4.201", "1.2.840.10008.1.2.4.202", "1.2.840.10008.1.2.4.203"}


def expected(ds: pydicom.Dataset) -> np.ndarray:
    """The image as the profile lays it out: [c,] [z,] y, x."""
    n = int(ds.get("NumberOfFrames", 1) or 1)
    rows, columns, spp = ds.Rows, ds.Columns, ds.SamplesPerPixel
    dtype = np.dtype(f"{'u' if ds.PixelRepresentation == 0 else ''}int{ds.BitsAllocated}" if ds.BitsAllocated > 1
                     else bool)
    if ds.file_meta.TransferSyntaxUID in NATIVE or ds.file_meta.TransferSyntaxUID == RLE:
        # as stored: pydicom's conversions need asking for
        frames = np.asarray(ds.pixel_array).ravel()[: n * rows * columns * spp]  # without excess pixel data
        frames = frames.reshape(n, rows, columns, *([spp] if spp > 1 else []))
    else:
        offsets = None
        if "ExtendedOffsetTable" in ds:
            offsets = (ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths)
        decoded = []
        for frame in generate_frames(ds.PixelData, number_of_frames=n, extended_offsets=offsets):
            if ds.file_meta.TransferSyntaxUID == "1.2.840.10008.1.2.4.50":
                colorspace = None
                if spp == 3:
                    colorspace = "RGB" if ds.PhotometricInterpretation == "RGB" else "YCBCR"
                decoded.append(imagecodecs.jpeg8_decode(frame, colorspace=colorspace,
                                                        outcolorspace="RGB" if spp == 3 else None))
            elif ds.file_meta.TransferSyntaxUID in LOSSLESS:
                # libjpeg-turbo, not the ljpeg decoder that imagecodecs_ljpeg calls: signed
                # pixels as their bit patterns, read as the data type below
                decoded.append(imagecodecs.jpeg8_decode(frame).astype(f"uint{ds.BitsAllocated}").view(dtype))
            elif ds.file_meta.TransferSyntaxUID in JPEGLS:
                decoded.append(imagecodecs.jpegls_decode(frame))
            elif ds.file_meta.TransferSyntaxUID in HTJ2K:
                decoded.append(imagecodecs.htj2k_decode(frame, planar=False))
            else:
                decoded.append(imagecodecs.jpeg2k_decode(frame))
        frames = np.stack(decoded).astype(dtype)
    frames = frames.astype(dtype)
    if ds.get("SOPClassUID") == WHOLE_SLIDE:
        width, height = ds.TotalPixelMatrixColumns, ds.TotalPixelMatrixRows
        across = -(-width // columns)
        down = -(-height // rows)
        full = np.zeros((down * rows, across * columns, *frames.shape[3:]), dtype)
        for f in range(n):
            r, c = divmod(f, across)
            full[r * rows : (r + 1) * rows, c * columns : (c + 1) * columns] = frames[f]
        image = full[:height, :width]
    else:
        image = frames if n > 1 else frames[0]
    return np.moveaxis(image, -1, 0) if spp == 3 else image


pydicom.config.convert_wrong_length_to_UN = True  # numeric values whose length is not a multiple of the size


def check(name: str, url: str, data: bytes, tmp: Path) -> tuple[bool, str]:
    out = tmp / "out.vzip"
    out.unlink(missing_ok=True)
    p = subprocess.run(["node", str(paths.JS_CONFORMANCE / "zarrify.ts"), "--allow-private-hosts", url,
                        str(out)], capture_output=True, text=True, check=False)
    if name.startswith("dicom_reject"):
        ok = p.returncode == 3 and not out.exists()
        return ok, ("rejected: " + p.stderr.strip()[-90:]) if ok else "NOT REJECTED " + p.stderr[-200:]
    if p.returncode:
        return False, f"FAILED: {p.stderr.strip()[-300:]}"
    root = zarr.open_group(refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES), mode="r", zarr_format=3)
    source = tmp / "source.dcm"
    source.write_bytes(data)
    header = source_problems(out, source, unquote(urlsplit(url).path).rsplit("/", 1)[-1])
    if header:
        return False, f"SOURCE: {header[:3]}"
    arr = root.get_array("0")
    got = ndarray(arr[...])
    want = expected(pydicom.dcmread(io.BytesIO(data)))
    if got.dtype != want.dtype or got.shape != want.shape:
        return False, f"{got.dtype} {got.shape} != {want.dtype} {want.shape}"
    if not np.array_equal(got, want):
        return False, f"pixels differ in {np.count_nonzero(got != want)} of {got.size} values"
    names = metadata_v3(arr).dimension_names
    assert names is not None
    return True, f"ok {list(names)} {got.shape} {got.dtype}"


def main(argv: list[str]) -> int:
    failures = 0
    with tempfile.TemporaryDirectory() as tmp:
        if argv:
            for target in argv:
                if target.startswith(("http://", "https://")):
                    # an http(s) URL, as checked above
                    req = urllib.request.Request(target, headers={"User-Agent": "refkv-verify"})  # noqa: S310
                    data = urllib.request.urlopen(req, timeout=600).read()  # noqa: S310
                    url = target
                else:
                    data = Path(target).read_bytes()
                    server = Server(Path(target).resolve().parent)
                    url = server.base + Path(target).name
                ok, message = check(Path(target).stem, url, data, Path(tmp))
                failures += not ok
                print(f"{Path(target).name[:60]:60s} {message}")
        else:
            fixtures = paths.of("dicom").fixtures
            server = Server(fixtures)
            for path in sorted(fixtures.glob("*.dcm")):
                ok, message = check(path.stem, server.base + path.name, path.read_bytes(), Path(tmp))
                failures += not ok
                print(f"{path.name:44s} {message}")
    print(f"\n{failures} failures")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
