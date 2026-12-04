"""Writes synthetic DICOM files to formats/dicom/fixtures/, covering the
rules of the DICOM profile (formats/dicom/spec.md §7
<https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#7-dicom-profile>): the native
transfer syntaxes in both byte orders, signed and 8/16/32-bit data, RGB planar and
interleaved, multi-frame images, JPEG, lossless JPEG and JPEG 2000 frames with
and without offset tables and split into fragments, whole-slide images, sequences of
undefined length before the pixel data, and the inputs the profile rejects
(`dicom_reject_*`).

The files are written with pydicom; JPEG, lossless JPEG and JPEG 2000 frames
are encoded with imagecodecs (lossless JPEG with libjpeg-turbo's lossless
mode). formats/dicom/tests/test_dicom.py checks the zarrified pixels against pydicom
(and imagecodecs, for the encapsulated frames).

Usage: uv run python formats/dicom/generators/write_fixtures.py
"""

from __future__ import annotations

import struct
import sys
from pathlib import Path
from typing import cast

import imagecodecs
import numpy as np
from pydicom.dataset import Dataset, FileMetaDataset
from pydicom.encaps import encapsulate, encapsulate_extended
from pydicom.filebase import DicomBytesIO
from pydicom.filewriter import write_dataset, write_file_meta_info
from pydicom.pixels.encoders.native import _encode_row
from pydicom.sequence import Sequence
from pydicom.uid import (
    HTJ2K,
    JPEG2000,
    UID,
    ExplicitVRBigEndian,
    ExplicitVRLittleEndian,
    HTJ2KLossless,
    HTJ2KLosslessRPCL,
    ImplicitVRLittleEndian,
    JPEG2000Lossless,
    JPEGBaseline8Bit,
    JPEGLossless,
    JPEGLosslessSV1,
    JPEGLSLossless,
    JPEGLSNearLossless,
    RLELossless,
    generate_uid,
)

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

OUT = paths.of("dicom").fixtures
SECONDARY_CAPTURE = UID("1.2.840.10008.5.1.4.1.1.7")
MULTIFRAME_GRAYSCALE = UID("1.2.840.10008.5.1.4.1.1.7.3")
CT = UID("1.2.840.10008.5.1.4.1.1.2")
WHOLE_SLIDE = UID("1.2.840.10008.5.1.4.1.1.77.1.6")
SEGMENTATION = UID("1.2.840.10008.5.1.4.1.1.66.4")
RNG = np.random.default_rng(6)


def image(sop_class: UID, rows: int, columns: int, spp: int = 1, photometric: str = "MONOCHROME2",
          bits: int = 8, stored: int | None = None, signed: bool = False, frames: int | None = None,
          planar: int | None = None) -> Dataset:
    ds = Dataset()
    ds.SOPClassUID = sop_class
    ds.SOPInstanceUID = generate_uid(prefix="1.2.826.0.1.3680043.8.498.", entropy_srcs=[str(rows), str(RNG.random())])
    ds.Modality = "OT"
    ds.SamplesPerPixel = spp
    ds.PhotometricInterpretation = photometric
    if spp == 3:
        ds.PlanarConfiguration = 0 if planar is None else planar
    if frames is not None:
        ds.NumberOfFrames = frames
    ds.Rows, ds.Columns = rows, columns
    ds.BitsAllocated = bits
    ds.BitsStored = bits if stored is None else stored
    ds.HighBit = ds.BitsStored - 1
    ds.PixelRepresentation = 1 if signed else 0
    return ds


def save(name: str, ds: Dataset, syntax: UID) -> None:
    meta = FileMetaDataset()
    meta.MediaStorageSOPClassUID = ds.SOPClassUID
    meta.MediaStorageSOPInstanceUID = ds.SOPInstanceUID
    meta.TransferSyntaxUID = syntax
    ds.file_meta = meta
    ds.preamble = b"\0" * 128
    ds.save_as(OUT / f"{name}.dcm", enforce_file_format=True)


def native(ds: Dataset, pixels: np.ndarray, big: bool = False, vr: str = "OW") -> Dataset:
    """Stores `pixels` ([frames,] rows, columns[, samples]) as native pixel data."""
    data = pixels
    if ds.SamplesPerPixel == 3 and ds.PlanarConfiguration == 1:
        data = np.moveaxis(pixels, -1, -3)  # samples before rows
    data = data.astype(data.dtype.newbyteorder(">" if big else "<"))
    raw = data.tobytes()
    ds.PixelData = raw + (b"\0" if len(raw) % 2 else b"")
    ds["PixelData"].VR = vr
    return ds


def ramp(shape: tuple[int, ...], dtype) -> np.ndarray:
    info = np.iinfo(dtype)
    return RNG.integers(max(info.min, -30000), min(info.max, 60000), size=shape, endpoint=True).astype(dtype)


def smooth(frames: int, rows: int, columns: int, spp: int) -> np.ndarray:
    """Smooth uint8 pictures, which JPEG keeps well."""
    y, x = np.mgrid[0:rows, 0:columns]
    out = np.empty((frames, rows, columns, spp), np.uint8)
    for f in range(frames):
        for s in range(spp):
            out[f, :, :, s] = (128 + 100 * np.sin((x + 3 * f + 7 * s) / 5) * np.cos((y - 2 * s) / 7)).astype(np.uint8)
    return out if spp == 3 else out[..., 0]


def jpeg(pixels: np.ndarray, photometric: str) -> bytes:
    # imagecodecs' stubs: an encoder gives bytes, without out=
    if photometric == "RGB":
        # Stored as RGB, then made silent about it (no APP14, component ids
        # 1, 2, 3): a decoder that guesses would take it for YCbCr, so the
        # profile's Adobe marker decides (formats/dicom/spec.md §7.5
        # <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>).
        rgb = imagecodecs.jpeg8_encode(pixels, level=95, colorspace="RGB", outcolorspace="RGB")
        return _strip_adobe(cast("bytes", rgb))
    if photometric == "YBR_FULL_422":
        return cast("bytes", imagecodecs.jpeg8_encode(pixels, level=95, subsampling="422"))
    if photometric == "YBR_FULL":
        return cast("bytes", imagecodecs.jpeg8_encode(pixels, level=95, subsampling="444"))
    return cast("bytes", imagecodecs.jpeg8_encode(pixels, level=95))


def _strip_adobe(stream: bytes) -> bytes:
    out, pos = bytearray(stream[:2]), 2
    while pos < len(stream):
        marker = stream[pos + 1]
        length = struct.unpack(">H", stream[pos + 2 : pos + 4])[0]
        segment = bytearray(stream[pos : pos + 2 + length])
        if marker == 0xC0:  # SOF0: component ids R, G, B -> 1, 2, 3
            for k in range(3):
                segment[10 + 3 * k] = k + 1
        if marker == 0xDA:  # SOS: the same
            for k in range(segment[4]):
                segment[5 + 2 * k] = k + 1
        if marker != 0xEE:
            out += segment
        pos += 2 + length
        if marker == 0xDA:
            out += stream[pos:]
            break
    return bytes(out)


def j2k(pixels: np.ndarray, mct: bool = True) -> bytes:
    j = imagecodecs.jpeg2k_encode(pixels, level=0, codecformat="J2K", reversible=True, mct=mct)
    return cast("bytes", j)  # imagecodecs' stubs: bytes, without out=


def ljpeg(pixels: np.ndarray, precision: int, predictor: int = 1) -> bytes:
    """A lossless JPEG (SOF3) stream of `pixels` ([rows, columns[, samples]]), its samples of
    `precision` bits stored without a color transform; signed pixels as their bit patterns."""
    data = pixels.view(np.uint16) if pixels.dtype == np.int16 else pixels
    space = "RGB" if pixels.ndim == 3 else None
    encoded = imagecodecs.jpeg8_encode(data, colorspace=space, outcolorspace=space, lossless=True, predictor=predictor,
                                       bitspersample=precision)
    return cast("bytes", encoded)


def _segment_before_sos(stream: bytes, segment: bytes) -> bytes:
    pos = 2
    while stream[pos + 1] != 0xDA:
        pos += 2 + struct.unpack(">H", stream[pos + 2 : pos + 4])[0]
    return stream[:pos] + segment + stream[pos:]


def _scan_header(stream: bytes, back: int, value: int) -> bytes:
    """The stream with the byte `back` bytes before the end of its SOS segment set to `value`
    (3: the predictor, Ss; 1: the point transform, Al): its header alone, which is all the
    profile reads."""
    pos = stream.index(b"\xff\xda")
    end = pos + 2 + struct.unpack(">H", stream[pos + 2 : pos + 4])[0]
    return stream[: end - back] + bytes([value]) + stream[end - back + 1 :]


def sequences(ds: Dataset) -> None:
    """Nested sequences of undefined length (and one of defined length, and
    an empty one) before the pixel data."""
    inner = Dataset()
    inner.CodeValue = "121327"
    inner.CodingSchemeDesignator = "DCM"
    inner.CodeMeaning = "Full fidelity image"
    item = Dataset()
    item.ReferencedSOPClassUID = SECONDARY_CAPTURE
    item.ReferencedSOPInstanceUID = generate_uid(entropy_srcs=["ref"])
    item.PurposeOfReferenceCodeSequence = Sequence([inner])
    item.PurposeOfReferenceCodeSequence.is_undefined_length = True
    inner.is_undefined_length_sequence_item = True
    item.is_undefined_length_sequence_item = True
    ds.SourceImageSequence = Sequence([item, Dataset()])
    ds["SourceImageSequence"].is_undefined_length = True
    ds.ReferencedImageSequence = Sequence([])
    ds["ReferencedImageSequence"].is_undefined_length = True
    ds.ReferencedStudySequence = Sequence([Dataset()])  # defined length, skipped


def shared_measures(ds: Dataset, spacing: list[str], between: str | None = None) -> None:
    pm = Dataset()
    pm.PixelSpacing = spacing
    if between is not None:
        pm.SpacingBetweenSlices = between
    fg = Dataset()
    fg.PixelMeasuresSequence = Sequence([pm])
    ds.SharedFunctionalGroupsSequence = Sequence([fg])


def whole_slide(ds: Dataset, width: int, height: int, organization: str = "TILED_FULL") -> None:
    ds.ImageType = ["ORIGINAL", "PRIMARY", "VOLUME", "NONE"]
    ds.DimensionOrganizationType = organization
    ds.TotalPixelMatrixColumns, ds.TotalPixelMatrixRows = width, height
    ds.TotalPixelMatrixFocalPlanes = 1
    ds.NumberOfOpticalPaths = 1
    shared_measures(ds, ["0.00025", "0.0005"])


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("*.dcm"):
        old.unlink()

    # ---- native
    ds = image(CT, 12, 10, bits=16, stored=12)
    ds.PixelSpacing = ["0.5", "0.25"]
    ds.WindowCenter, ds.WindowWidth = "40", "400"
    ds.RescaleIntercept, ds.RescaleSlope = "-1024", "1"
    save("dicom_implicit_mono16", native(ds, ramp((12, 10), np.uint16) & 0x0FFF), ImplicitVRLittleEndian)
    # The same file with a TIFF header in its preamble, as some toolkits write
    # it: §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input> tests for DICM
    # first, so it is still DICOM.
    (OUT / "dicom_tiff_preamble.dcm").write_bytes(
        b"II*\0" + (OUT / "dicom_implicit_mono16.dcm").read_bytes()[4:])

    ds = image(MULTIFRAME_GRAYSCALE, 6, 9, photometric="MONOCHROME1", bits=16, signed=True, frames=4)
    ds.SpacingBetweenSlices = "2.5"
    save("dicom_explicit_signed16_frames", native(ds, ramp((4, 6, 9), np.int16)), ExplicitVRLittleEndian)

    ds = image(MULTIFRAME_GRAYSCALE, 5, 7, bits=16, frames=2)
    ds.PixelSpacing = ["0.1", "0.1"]
    save("dicom_bigendian_mono16", native(ds, ramp((2, 5, 7), np.uint16), big=True), ExplicitVRBigEndian)

    ds = image(MULTIFRAME_GRAYSCALE, 3, 5, bits=8, frames=3)
    save("dicom_bigendian_mono8_ob", native(ds, ramp((3, 3, 5), np.uint8), big=True, vr="OB"), ExplicitVRBigEndian)

    ds = image(SECONDARY_CAPTURE, 4, 6, bits=32, signed=True)
    save("dicom_explicit_int32", native(ds, ramp((4, 6), np.int32)), ExplicitVRLittleEndian)

    ds = image(SECONDARY_CAPTURE, 5, 3, bits=8)
    sequences(ds)
    shared_measures(ds, ["0.2", "0.3"])
    ds.PixelSpacing = ["9", "9"]  # the shared functional groups' come first
    save("dicom_explicit_sequences_mono8", native(ds, ramp((5, 3), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    ds = image(SECONDARY_CAPTURE, 4, 5, bits=16, stored=10)
    sequences(ds)
    save("dicom_implicit_sequences_mono16", native(ds, ramp((4, 5), np.uint16) & 0x3FF), ImplicitVRLittleEndian)

    ds = image(MULTIFRAME_GRAYSCALE, 5, 6, spp=3, photometric="RGB", frames=2, planar=0)
    save("dicom_rgb_interleaved", native(ds, ramp((2, 5, 6, 3), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    ds = image(MULTIFRAME_GRAYSCALE, 5, 6, spp=3, photometric="RGB", frames=2, planar=1)
    save("dicom_rgb_planar", native(ds, ramp((2, 5, 6, 3), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    ds = image(SECONDARY_CAPTURE, 3, 3, spp=3, photometric="RGB", bits=16, planar=1)
    save("dicom_rgb_planar16_implicit", native(ds, ramp((3, 3, 3), np.uint16)), ImplicitVRLittleEndian)

    # ---- JPEG Baseline
    pixels = smooth(3, 16, 16, 1)
    ds = image(MULTIFRAME_GRAYSCALE, 16, 16, frames=3)
    ds.PixelData = encapsulate([jpeg(p, "MONOCHROME2") for p in pixels], has_bot=True)
    save("dicom_jpeg_mono_bot", ds, JPEGBaseline8Bit)

    pixels = smooth(2, 16, 24, 3)
    ds = image(MULTIFRAME_GRAYSCALE, 16, 24, spp=3, photometric="YBR_FULL_422", frames=2)
    ds.PixelData = encapsulate([jpeg(p, "YBR_FULL_422") for p in pixels], has_bot=False)
    save("dicom_jpeg_ybr422_nobot", ds, JPEGBaseline8Bit)

    pixels = smooth(2, 16, 16, 3)
    ds = image(MULTIFRAME_GRAYSCALE, 16, 16, spp=3, photometric="RGB", frames=2)
    ds.PixelData = encapsulate([jpeg(p, "RGB") for p in pixels], fragments_per_frame=3, has_bot=True)
    save("dicom_jpeg_rgb_fragments_bot", ds, JPEGBaseline8Bit)

    pixels = smooth(3, 8, 16, 3)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 16, spp=3, photometric="YBR_FULL", frames=3)
    ds.PixelData, ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths = encapsulate_extended(
        [jpeg(p, "YBR_FULL") for p in pixels])
    save("dicom_jpeg_ybr_eot", ds, JPEGBaseline8Bit)

    pixels = smooth(1, 16, 16, 1)
    ds = image(SECONDARY_CAPTURE, 16, 16, photometric="MONOCHROME1")
    ds.PixelData = encapsulate([jpeg(pixels[0], "MONOCHROME2")], fragments_per_frame=4, has_bot=False)
    save("dicom_jpeg_single_frame_fragments", ds, JPEGBaseline8Bit)

    # ---- JPEG 2000
    pixels = ramp((3, 9, 7), np.uint16) & 0x0FFF
    ds = image(MULTIFRAME_GRAYSCALE, 9, 7, bits=16, stored=12, frames=3)
    ds.PixelData, ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths = encapsulate_extended(
        [j2k(p) for p in pixels])
    save("dicom_j2k_mono16_eot", ds, JPEG2000Lossless)

    pixels = ramp((2, 8, 8, 3), np.uint8)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, spp=3, photometric="YBR_RCT", frames=2)
    ds.PixelData = encapsulate([j2k(p) for p in pixels], fragments_per_frame=2, has_bot=True)
    save("dicom_j2k_rct_fragments_bot", ds, JPEG2000Lossless)

    pixels = ramp((2, 6, 5, 3), np.uint8)
    ds = image(MULTIFRAME_GRAYSCALE, 6, 5, spp=3, photometric="RGB", frames=2)
    ds.PixelData = encapsulate([j2k(p, mct=False) for p in pixels], has_bot=False)
    save("dicom_j2k_rgb_nobot", ds, JPEG2000)

    pixels = ramp((7, 6), np.int16)
    ds = image(SECONDARY_CAPTURE, 7, 6, bits=16, signed=True)
    ds.PixelData = encapsulate([j2k(pixels)], has_bot=True)
    sequences(ds)
    save("dicom_j2k_signed16", ds, JPEG2000Lossless)

    # ---- whole-slide images: 40 x 30 pixels in 16 x 16 tiles, 3 across and 2 down
    tiles = smooth(6, 16, 16, 3)
    ds = image(WHOLE_SLIDE, 16, 16, spp=3, photometric="YBR_FULL_422", frames=6)
    whole_slide(ds, 40, 30)
    ds.PixelData = encapsulate([jpeg(t, "YBR_FULL_422") for t in tiles], has_bot=True)
    save("dicom_wsi_tiled_full_jpeg", ds, JPEGBaseline8Bit)

    ds = image(WHOLE_SLIDE, 8, 8, frames=4)
    whole_slide(ds, 13, 9)
    save("dicom_wsi_tiled_full_native", native(ds, ramp((4, 8, 8), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    rejects()


def rejects() -> None:
    def mono(frames: int | None = None, bits: int = 8) -> Dataset:
        return image(MULTIFRAME_GRAYSCALE if frames else SECONDARY_CAPTURE, 4, 4, bits=bits, frames=frames)

    def pixels(ds: Dataset, n: int = 1) -> Dataset:
        return native(ds, ramp((n, 4, 4), np.uint8 if ds.BitsAllocated == 8 else np.uint16), vr="OB")

    for name, syntax in (("dicom_reject_rle", RLELossless), ("dicom_reject_jpegls", JPEGLSLossless)):
        ds = mono()
        ds.PixelData = encapsulate([bytes(16)])
        save(name, ds, syntax)

    ds = image(SECONDARY_CAPTURE, 4, 4, photometric="PALETTE COLOR")
    save("dicom_reject_palette", pixels(ds), ExplicitVRLittleEndian)

    ds = image(SECONDARY_CAPTURE, 4, 4, spp=3, photometric="YBR_FULL")
    save("dicom_ybr_full_native", native(ds, ramp((4, 4, 3), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    ds = image(WHOLE_SLIDE, 4, 4, frames=4)
    whole_slide(ds, 8, 8, organization="TILED_SPARSE")
    save("dicom_reject_tiled_sparse", pixels(ds, 4), ExplicitVRLittleEndian)

    ds = image(WHOLE_SLIDE, 4, 4, frames=8)
    whole_slide(ds, 8, 8)
    ds.TotalPixelMatrixFocalPlanes = 2
    save("dicom_reject_focal_planes", pixels(ds, 8), ExplicitVRLittleEndian)

    ds = image(WHOLE_SLIDE, 4, 4, frames=3)
    whole_slide(ds, 8, 8)
    save("dicom_reject_wsi_frames", pixels(ds, 3), ExplicitVRLittleEndian)

    tiles = smooth(2, 8, 8, 1)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=2)
    ds.PixelData = encapsulate([jpeg(t, "MONOCHROME2") for t in tiles], fragments_per_frame=2, has_bot=False)
    save("dicom_reject_fragments_without_offsets", ds, JPEGBaseline8Bit)

    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=2)
    data = bytearray(encapsulate([jpeg(t, "MONOCHROME2") for t in tiles], fragments_per_frame=2, has_bot=True))
    data[12:16] = struct.pack("<I", struct.unpack("<I", data[12:16])[0] + 2)  # not a fragment's position
    ds.PixelData = bytes(data)
    save("dicom_reject_bot_offset", ds, JPEGBaseline8Bit)

    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=2)
    eot = encapsulate_extended([jpeg(t, "MONOCHROME2") for t in tiles])
    ds.PixelData = encapsulate([jpeg(t, "MONOCHROME2") for t in tiles], has_bot=True)
    ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths = eot[1], eot[2]
    save("dicom_reject_eot_with_bot", ds, JPEGBaseline8Bit)

    ds = mono(frames=3)
    save("dicom_reject_short_pixel_data", pixels(ds, 2), ExplicitVRLittleEndian)

    ds = mono()
    ds.HighBit = 3
    save("dicom_reject_high_bit", pixels(ds), ExplicitVRLittleEndian)

    ds = image(SECONDARY_CAPTURE, 4, 4, bits=16)
    ds.BitsAllocated, ds.BitsStored, ds.HighBit = 12, 12, 11
    save("dicom_reject_bits_allocated", native(ds, ramp((4, 4), np.uint16)), ExplicitVRLittleEndian)

    ds = mono(frames=2)
    save("dicom_reject_bigendian_ow8", native(ds, ramp((2, 4, 4), np.uint8), big=True, vr="OW"),
         ExplicitVRBigEndian)

    ds = mono()
    ds.NumberOfFrames = 0
    save("dicom_reject_zero_frames", pixels(ds), ExplicitVRLittleEndian)

    ds = mono()
    sequences(ds)
    save("dicom_reject_no_pixel_data", ds, ExplicitVRLittleEndian)

    ds = mono()
    sequences(ds)
    save("dicom_reject_misplaced_delimiter", pixels(ds), ExplicitVRLittleEndian)
    _patch(  # the sequence delimiter of SourceImageSequence becomes an item delimiter
        "dicom_reject_misplaced_delimiter",
        lambda b: b.replace(b"\xfe\xff\xdd\xe0\x00\x00\x00\x00", b"\xfe\xff\x0d\xe0\x00\x00\x00\x00", 1))

    ds = mono()
    sequences(ds)
    save("dicom_reject_truncated_sequence", pixels(ds), ExplicitVRLittleEndian)
    _patch("dicom_reject_truncated_sequence", lambda b: b[: b.index(bytes.fromhex("08001221") + b"SQ") + 40])

    ds = mono()
    ds.Rows = 4
    save("dicom_reject_unknown_vr", pixels(ds), ExplicitVRLittleEndian)
    _patch("dicom_reject_unknown_vr", lambda b: b.replace(b"\x28\x00\x10\x00US", b"\x28\x00\x10\x00ZZ", 1))

    ds = mono()
    save("dicom_reject_rows_vr", pixels(ds), ExplicitVRLittleEndian)
    _patch("dicom_reject_rows_vr", lambda b: b.replace(b"\x28\x00\x10\x00US", b"\x28\x00\x10\x00SS", 1))

    ds = mono()
    nested = Dataset()
    for _ in range(65):
        outer = Dataset()
        outer.ReferencedImageSequence = Sequence([nested])
        outer["ReferencedImageSequence"].is_undefined_length = True
        nested = outer
    ds.ReferencedImageSequence = nested.ReferencedImageSequence
    ds["ReferencedImageSequence"].is_undefined_length = True
    save("dicom_reject_depth", pixels(ds), ExplicitVRLittleEndian)


def later() -> None:
    """Fixtures added after the others, last so that the seeded UIDs of the
    others do not change."""
    # Cine frames: the Frame Increment Pointer names Frame Time, so the frames
    # are along t, 33.3 ms apart (formats/dicom/spec.md §4
    # <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#4-output>).
    ds = image(MULTIFRAME_GRAYSCALE, 4, 6, bits=8, frames=5)
    ds.FrameIncrementPointer = 0x00181063
    ds.FrameTime = "33.3"
    save("dicom_cine_frame_time", native(ds, ramp((5, 4, 6), np.uint8)), ExplicitVRLittleEndian)

    # A Frame Increment Pointer whose length is not a multiple of 4.
    ds = image(MULTIFRAME_GRAYSCALE, 4, 4, frames=2)
    ds.FrameIncrementPointer = 0x00181063
    save("dicom_reject_increment_length", native(ds, ramp((2, 4, 4), np.uint8), vr="OB"), ExplicitVRLittleEndian)
    _patch("dicom_reject_increment_length", lambda b: b.replace(
        b"\x28\x00\x09\x00AT\x04\x00\x18\x00\x63\x10", b"\x28\x00\x09\x00AT\x02\x00\x18\x00", 1))


def reconstruction() -> None:
    """Values the source metadata keeps as arrays, on refkv_source, and elements
    after Pixel Data (formats/dicom/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>)."""
    ds = image(MULTIFRAME_GRAYSCALE, 4, 4, bits=8, frames=2)
    ds.add_new(0x00091010, "OB", bytes(range(200)))  # a large private binary value: an array
    ds.add_new(0x00090010, "LO", "VZIP TEST")
    ds.add_new(0x00283006, "US", list(range(100)))  # LUT Data: 100 values, an array
    frames = Sequence()
    for z in range(2):
        item = Dataset()
        pos = Dataset()
        pos.ImagePositionPatient = ["0", "0", str(z)]
        item.PlanePositionSequence = Sequence([pos])
        frames.append(item)
    ds.PerFrameFunctionalGroupsSequence = frames  # on refkv_source
    icon = Dataset()
    icon.Rows, icon.Columns, icon.BitsAllocated, icon.BitsStored = 8, 8, 8, 8
    icon.add_new(0x7FE00010, "OB", bytes(64 + 8 * 8 - 64))  # 64 bytes: kept as InlineBinary
    big_icon = Dataset()
    big_icon.add_new(0x7FE00010, "OB", bytes(range(100)))  # 100 bytes: an array
    ds.IconImageSequence = Sequence([icon, big_icon])
    ds = native(ds, ramp((2, 4, 4), np.uint8), vr="OB")
    ds.add_new(0x7FE10010, "LO", "VZIP AFTER")  # after Pixel Data: still metadata
    ds.add_new(0x7FE11001, "OB", bytes(range(90)))
    ds.add_new(0xFFFCFFFC, "OB", bytes(16))  # padding: not recorded
    save("dicom_reconstruction", ds, ExplicitVRLittleEndian)


def _patch(name: str, f) -> None:
    path = OUT / f"{name}.dcm"
    before = path.read_bytes()
    after = f(before)
    assert after != before, name
    path.write_bytes(after)


def review() -> None:
    """What else the source metadata keeps (formats/dicom/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>):
    duplicate elements, values under a multibyte character set, large values,
    per-frame values, a preamble, and the pixel data that no frame holds."""
    def encode(ds: Dataset) -> bytes:
        fp = DicomBytesIO()
        fp.is_little_endian, fp.is_implicit_VR = True, False
        write_dataset(fp, ds)
        return fp.getvalue()

    def element(tag: int, vr: str, value: bytes, length: int | None = None) -> bytes:
        """An element in explicit VR little endian, of any length and order."""
        n = len(value) if length is None else length
        if vr in ("OB", "OD", "OF", "OL", "OV", "OW", "SQ", "SV", "UC", "UN", "UR", "UT", "UV"):
            return struct.pack("<HH2sHI", tag >> 16, tag & 0xFFFF, vr.encode(), 0, n) + value
        return struct.pack("<HH2sH", tag >> 16, tag & 0xFFFF, vr.encode(), n) + value

    def item(body: bytes, undefined: bool = False) -> bytes:
        if undefined:
            return struct.pack("<HHI", 0xFFFE, 0xE000, 0xFFFFFFFF) + body + struct.pack("<HHI", 0xFFFE, 0xE00D, 0)
        return struct.pack("<HHI", 0xFFFE, 0xE000, len(body)) + body

    def raw(name: str, ds: Dataset, parts: list[bytes], preamble: bytes = bytes(128)) -> None:
        """A file of `parts`, as they are: pydicom does not write duplicates."""
        meta = FileMetaDataset()
        meta.MediaStorageSOPClassUID = ds.SOPClassUID
        meta.MediaStorageSOPInstanceUID = ds.SOPInstanceUID
        meta.TransferSyntaxUID = ExplicitVRLittleEndian
        fp = DicomBytesIO()
        fp.is_little_endian, fp.is_implicit_VR = True, False
        write_file_meta_info(fp, meta, enforce_standard=True)
        (OUT / f"{name}.dcm").write_bytes(preamble + b"DICM" + fp.getvalue() + b"".join(parts))

    def pixels(ds: Dataset, n: int = 1) -> bytes:
        px = Dataset()
        px.PixelData = ramp((n, ds.Rows, ds.Columns), np.uint8).tobytes()
        px["PixelData"].VR = "OB"
        return encode(px)

    # Duplicates: a later element with a tag already in its dataset, at the top
    # level (a sequence among them) and in an item. After Pixel Data, a sequence
    # of undefined length, then a duplicate, which ends the elements: the rest
    # is trailing bytes.
    ds = image(SECONDARY_CAPTURE, 4, 4)
    ds.PatientName = "First^Name"
    ref = Dataset()
    ref.ReferencedSOPInstanceUID = "1.2.3"
    ds.ReferencedImageSequence = Sequence([ref])
    dup = Dataset()
    dup.PatientName = "Second^Name"
    refs = [Dataset(), Dataset()]
    refs[0].ReferencedSOPInstanceUID, refs[1].ReferencedSOPInstanceUID = "4.5.6", "7.8"
    dup.ReferencedImageSequence = Sequence(refs)
    code = element(0x00080100, "SH", b"A1") + element(0x00080102, "SH", b"DCM ") + element(0x00080100, "SH", b"B2")
    after = (element(0x7FE10010, "LO", b"VZIP AFTER")
             + element(0x7FE11010, "SQ", item(element(0x00080100, "SH", b"C3"), undefined=True)
                       + struct.pack("<HHI", 0xFFFE, 0xE0DD, 0), length=0xFFFFFFFF)
             + element(0x00100010, "PN", b"Third^Name")
             + element(0x7FE10011, "LO", b"TRAILING"))
    raw("dicom_duplicates", ds, [encode(ds), encode(dup), element(0x00082112, "SQ", item(code)), pixels(ds), after])

    # Multibyte character sets: GBK, whose second bytes include 5C, inherited by
    # one item and overridden by another; and ISO 2022 IR 87, where 3D and 5C
    # occur inside the escaped characters.
    ds = image(SECONDARY_CAPTURE, 4, 4)
    ds.SpecificCharacterSet = "GBK"
    ds.InstitutionName = "\u4e57 Hospital"  # GBK 81 5C
    ds.PatientName = "\u4e57^\u592a\u90ce"
    inherits, utf8 = Dataset(), Dataset()
    inherits.CodeMeaning = "\u4e57"
    utf8.SpecificCharacterSet = "ISO_IR 192"
    utf8.CodeMeaning = "\u00dcn\u00efcode"
    ds.ConceptNameCodeSequence = Sequence([inherits, utf8])
    save("dicom_charset_gbk", native(ds, ramp((4, 4), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    ds = image(SECONDARY_CAPTURE, 4, 4)
    ds.SpecificCharacterSet = ["", "ISO 2022 IR 87"]
    ds.PatientName = "Yamada^Tarou=\u5c71\u7530^\u592a\u90ce=\u3084\u307e\u3060^\u305f\u308d\u3046"
    ds.StudyDescription = "\u4fd1X"  # JIS 50 5C
    save("dicom_charset_jis", native(ds, ramp((4, 4), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    # Large values, and values that are not what their VR says.
    ds = image(SECONDARY_CAPTURE, 4, 4)
    ds.SpatialResolution = "9007199254740993"  # not a binary64 value: text
    ds.SliceThickness = "0.1000000000000000055511151231257827"
    ds.add_new(0x30060050, "DS", [str(x / 4) for x in range(100)])  # 100 values: an array of their text
    ds.add_new(0x00081160, "IS", list(range(70)))
    ds.add_new(0x0040A160, "UT", "x" * 70000)  # over 64 KiB: an array
    series = Sequence()
    for i in range(300):
        d = Dataset()
        d.SeriesInstanceUID = f"1.2.826.0.1.3680043.8.498.{i}"
        series.append(d)
    ds.ReferencedSeriesSequence = series  # over 16 KiB as JSON: on refkv_source
    odd = (element(0x00090010, "LO", b"VZIP")
           + element(0x00091001, "US", b"\x01\x02\x03")  # not whole values: as stored
           + element(0x00091002, "AT", b"\x28\x00\x10\x00\x28\x00")
           + element(0x00091003, "FL", bytes(i % 251 for i in range(70 * 4 + 2))))  # and large: an array of bytes
    raw("dicom_large_values", ds, [encode(ds), odd, pixels(ds)], preamble=b"VZIP PREAMBLE".ljust(128, b"."))

    # Per-frame values, gathered across the frames: of one length (an array of
    # bytes, and one of values) or not (a family).
    ds = image(MULTIFRAME_GRAYSCALE, 2, 3, frames=4)
    frames = Sequence()
    for f in range(4):
        fg = Dataset()
        fg.add_new(0x00090010, "LO", "VZIP")
        fg.add_new(0x00091001, "OB", bytes([f]) * 100)
        fg.add_new(0x00091002, "US", list(range(f, f + 70)))
        fg.add_new(0x00091003, "OB", bytes(range(80 + 2 * f)))
        content = Dataset()
        content.FrameAcquisitionNumber = f
        fg.FrameContentSequence = Sequence([content])
        frames.append(fg)
    ds.PerFrameFunctionalGroupsSequence = frames
    save("dicom_per_frame_values", native(ds, ramp((4, 2, 3), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    # Native pixel data longer than its frames.
    ds = image(MULTIFRAME_GRAYSCALE, 4, 4, frames=2)
    native(ds, ramp((2, 4, 4), np.uint8), vr="OB")
    ds.PixelData += bytes(range(1, 7))
    save("dicom_pixel_extra", ds, ExplicitVRLittleEndian)

    # An Extended Offset Table that skips fragments: one before the first frame,
    # one between the first and the second.
    tiles = smooth(3, 8, 8, 1)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=3)

    def fragment(b: bytes) -> bytes:
        return item(b + (b"\0" if len(b) % 2 else b""))

    body = fragment(b"unreferenced")
    offsets, lengths = [], []
    for k, t in enumerate(tiles):
        if k == 1:
            body += fragment(b"skipped fragment")
        f = fragment(jpeg(t, "MONOCHROME2"))
        offsets.append(len(body))
        lengths.append(len(f) - 8)
        body += f
    ds.PixelData = item(b"") + body
    ds["PixelData"].is_undefined_length = True
    ds.ExtendedOffsetTable = struct.pack("<3Q", *offsets)
    ds.ExtendedOffsetTableLengths = struct.pack("<3Q", *lengths)
    save("dicom_eot_unreferenced", ds, JPEGBaseline8Bit)


def review2() -> None:
    """More of what the source metadata keeps (formats/dicom/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>):
    per-frame values whose paths nest, numbers too long to convert, a root
    kept small, and Extended Offset Table frames without their item headers;
    and a JPEG frame that is not a JPEG stream, which the profile rejects."""
    def encode(ds: Dataset) -> bytes:
        fp = DicomBytesIO()
        fp.is_little_endian, fp.is_implicit_VR = True, False
        write_dataset(fp, ds)
        return fp.getvalue()

    def element(tag: int, vr: str, value: bytes) -> bytes:
        if vr in ("OB", "OD", "OF", "OL", "OV", "OW", "SQ", "SV", "UC", "UN", "UR", "UT", "UV"):
            return struct.pack("<HH2sHI", tag >> 16, tag & 0xFFFF, vr.encode(), 0, len(value)) + value
        return struct.pack("<HH2sH", tag >> 16, tag & 0xFFFF, vr.encode(), len(value)) + value

    def item(body: bytes) -> bytes:
        return struct.pack("<HHI", 0xFFFE, 0xE000, len(body)) + body

    def raw(name: str, ds: Dataset, parts: list[bytes], syntax: UID = ExplicitVRLittleEndian,
            meta_extra: bytes = b"") -> None:
        """A file of `parts`, as they are, after a File Meta Information that
        ends with `meta_extra`."""
        meta = (element(0x00020001, "OB", b"\0\1")
                + element(0x00020002, "UI", ds.SOPClassUID.encode() + b"\0" * (len(ds.SOPClassUID) % 2))
                + element(0x00020003, "UI", ds.SOPInstanceUID.encode() + b"\0" * (len(ds.SOPInstanceUID) % 2))
                + element(0x00020010, "UI", syntax.encode() + b"\0" * (len(syntax) % 2))
                + meta_extra)
        group = element(0x00020000, "UL", struct.pack("<I", len(meta)))
        (OUT / f"{name}.dcm").write_bytes(bytes(128) + b"DICM" + group + meta + b"".join(parts))

    def native_pixels(ds: Dataset, n: int = 1) -> bytes:
        return element(0x7FE00010, "OB", ramp((n, ds.Rows, ds.Columns), np.uint8).tobytes())

    def around(ds: Dataset, middle: bytes, at: int) -> bytes:
        """The dataset, with `middle` before its first tag from `at`."""
        lower, upper = Dataset(), Dataset()
        for el in ds:
            (lower if el.tag < at else upper).add(el)
        return encode(lower) + middle + encode(upper)

    # Per-frame values whose paths within their items nest: (0020,9111) is a
    # sequence that breaks a rule (its bytes) in item 0, and holds a value
    # that is an array in item 1; (0009,1001) is a value in item 0, and a
    # sequence that holds one in item 1.
    ds = image(MULTIFRAME_GRAYSCALE, 2, 2, frames=2)
    broken = element(0x00209111, "SQ", element(0x00100010, "PN", b"AB"))  # an element where an item is expected
    holds = element(0x00209111, "SQ", item(element(0x00091001, "OB", bytes(range(100)))))
    first = element(0x00090010, "LO", b"VZIP") + element(0x00091001, "OB", bytes(100)) + broken
    second = (element(0x00090010, "LO", b"VZIP")
              + element(0x00091001, "SQ", item(element(0x00091002, "OB", bytes(range(1, 101))))) + holds)
    raw("dicom_per_frame_nested", ds, [encode(ds), element(0x52009230, "SQ", item(first) + item(second)),
                                        native_pixels(ds, 2)])

    # Numbers too long to convert: an IS value of 5000 digits, and DS values
    # whose exponents have 5001 digits, of which the first are leading zeros
    # (10), or not (out of range: text); and with digits all zero (0).
    ds = image(SECONDARY_CAPTURE, 2, 2)
    long_is = element(0x00200012, "IS", b"-" + b"9" * 4999)
    long_ds = element(0x00201041, "DS", b"1e" + b"0" * 5000 + b"1\\1e-" + b"1" * 5001 + b"\\0e" + b"9" * 5000 + b" ")
    raw("dicom_long_numbers", ds, [around(ds, long_is + long_ds, 0x00280000), native_pixels(ds)])

    # A root kept small: a File Meta Information duplicate of over 16 KiB, and
    # private text values of under 16 KiB each that make the dataset too large
    # for the root, of which the largest move to refkv_source, the first by tag
    # of two of equal size.
    ds = image(SECONDARY_CAPTURE, 2, 2)
    duplicates = b"".join(element(0x00020013, "SH", b"VZIP%04d" % i + b"." * 992) for i in range(20))
    private = element(0x00110010, "LO", b"VZIP")
    for k, n in enumerate((14000, 15002, 12000, 15002, 9000)):
        private += element(0x00111000 + k, "LT", bytes(65 + (i + k) % 26 for i in range(n)))
    raw("dicom_root_budget", ds, [around(ds, private, 0x00280000), native_pixels(ds)],
        meta_extra=element(0x00020013, "SH", b"VZIP") + duplicates)

    # An Extended Offset Table whose second frame's item is longer than the
    # frame (two bytes of padding after it): the 8 bytes before each frame's
    # data are kept with the bytes between the frames.
    tiles = smooth(3, 8, 8, 1)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=3)
    body, offsets, lengths = b"", [], []
    for k, t in enumerate(tiles):
        f = jpeg(t, "MONOCHROME2")
        f += b"\0" * (len(f) % 2)
        offsets.append(len(body))
        lengths.append(len(f))
        body += item(f + (b"\0\0" if k == 1 else b""))
    ds.PixelData = item(b"") + body
    ds["PixelData"].is_undefined_length = True
    ds.ExtendedOffsetTable = struct.pack("<3Q", *offsets)
    ds.ExtendedOffsetTableLengths = struct.pack("<3Q", *lengths)
    save("dicom_eot_item_headers", ds, JPEGBaseline8Bit)

    # An RGB JPEG frame that does not start with SOI (FF D8): its color
    # transform cannot be made explicit.
    ds = image(SECONDARY_CAPTURE, 8, 8, spp=3, photometric="RGB")
    ds.PixelData = encapsulate([jpeg(smooth(1, 8, 8, 3)[0], "RGB")[2:]])
    ds["PixelData"].is_undefined_length = True
    save("dicom_reject_jpeg_soi", ds, JPEGBaseline8Bit)


def review3() -> None:
    """Round three (formats/dicom/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>,
    formats/dicom/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>):
    native pixel data that runs past the file and overlapping Extended Offset
    Table frames, which the profile rejects; group lengths and offset tables
    that are not layout; explicit UN values in big endian; per-frame values
    as columns; and a frame of several fragments, one of them empty."""
    def encode(ds: Dataset, little: bool = True) -> bytes:
        fp = DicomBytesIO()
        fp.is_little_endian, fp.is_implicit_VR = little, False
        write_dataset(fp, ds)
        return fp.getvalue()

    def element(tag: int, vr: str, value: bytes, length: int | None = None, little: bool = True) -> bytes:
        n = len(value) if length is None else length
        o = "<" if little else ">"
        if vr in ("OB", "OD", "OF", "OL", "OV", "OW", "SQ", "SV", "UC", "UN", "UR", "UT", "UV"):
            return struct.pack(o + "HH2sHI", tag >> 16, tag & 0xFFFF, vr.encode(), 0, n) + value
        return struct.pack(o + "HH2sH", tag >> 16, tag & 0xFFFF, vr.encode(), n) + value

    def item(body: bytes) -> bytes:
        return struct.pack("<HHI", 0xFFFE, 0xE000, len(body)) + body

    def text(b: bytes) -> bytes:
        return b + b" " * (len(b) % 2)

    def raw(name: str, ds: Dataset, parts: list[bytes], syntax: UID = ExplicitVRLittleEndian) -> None:
        meta = (element(0x00020001, "OB", b"\0\1")
                + element(0x00020002, "UI", ds.SOPClassUID.encode() + b"\0" * (len(ds.SOPClassUID) % 2))
                + element(0x00020003, "UI", ds.SOPInstanceUID.encode() + b"\0" * (len(ds.SOPInstanceUID) % 2))
                + element(0x00020010, "UI", syntax.encode() + b"\0" * (len(syntax) % 2)))
        group = element(0x00020000, "UL", struct.pack("<I", len(meta)))  # its group's length: layout
        (OUT / f"{name}.dcm").write_bytes(bytes(128) + b"DICM" + group + meta + b"".join(parts))

    def around(ds: Dataset, middle: bytes, at: int, little: bool = True) -> bytes:
        lower, upper = Dataset(), Dataset()
        for el in ds:
            (lower if el.tag < at else upper).add(el)
        return encode(lower, little) + middle + encode(upper, little)

    # Native Pixel Data whose length runs past the end of the file, with
    # frames that lie within it.
    ds = image(SECONDARY_CAPTURE, 2, 2)
    raw("dicom_reject_pixel_past_eof", ds, [encode(ds), element(0x7FE00010, "OB", bytes(4), length=104)])

    # Extended Offset Table frames whose items overlap: both at offset 0.
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=2)
    f = jpeg(smooth(1, 8, 8, 1)[0], "MONOCHROME2")
    f += b"\0" * (len(f) % 2)
    ds.PixelData = item(b"") + item(f)
    ds["PixelData"].is_undefined_length = True
    ds.ExtendedOffsetTable = struct.pack("<2Q", 0, 0)
    ds.ExtendedOffsetTableLengths = struct.pack("<2Q", len(f), len(f))
    save("dicom_reject_eot_overlap", ds, JPEGBaseline8Bit)

    # Group lengths: of group 0008 (its run's length: layout), of a private
    # group, one that differs from its run's length, two of one tag (all three
    # kept), and one in an item (layout); an offset table in an item and
    # after native Pixel Data (kept); and a sequence that breaks a rule, of
    # under 64 bytes (its bytes, inline).
    ds = image(SECONDARY_CAPTURE, 2, 2)
    run8 = element(0x00080016, "UI", ds.SOPClassUID.encode() + b"\0" * (len(ds.SOPClassUID) % 2))
    in_item = element(0x00080000, "UL", struct.pack("<I", 8 + 6)) + element(0x00081150, "UI", b"1.2.3\0")
    in_item += element(0x7FE00001, "OV", struct.pack("<Q", 7))
    run8 += element(0x00081140, "SQ", item(in_item))
    lower = (element(0x00080000, "UL", struct.pack("<I", len(run8))) + run8
             + element(0x00090000, "UL", struct.pack("<I", 12)) + element(0x00090010, "LO", b"VZIP")
             + element(0x00100000, "UL", struct.pack("<I", 99)) + element(0x00100010, "PN", b"Doe^Jane")
             + element(0x00180000, "UL", struct.pack("<I", 12)) + element(0x00180050, "DS", b"0.5 ")
             + element(0x00180000, "UL", struct.pack("<I", 0))
             + element(0x00209222, "SQ", element(0x00100010, "PN", b"AB")))  # an element where an item is expected
    after = (element(0x7FE00001, "OV", struct.pack("<Q", 123456789))
             + element(0x7FE00002, "OV", struct.pack("<Q", 42)) + element(0x7FE10010, "LO", b"KEEP"))
    upper = Dataset()
    for el in ds:
        if el.tag >= 0x00280000:
            upper.add(el)
    raw("dicom_layout_tags", ds, [lower, encode(upper), element(0x7FE00010, "OB", ramp((1, 2, 2), np.uint8).tobytes()),
                                  after])

    # An Extended Offset Table, with a group length of group 7FE0 that runs to
    # the end of Pixel Data (layout), and a second table of each tag, which is
    # kept, as a duplicate.
    tiles = smooth(2, 8, 8, 1)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=2)
    body, offsets, lengths = b"", [], []
    for t in tiles:
        f = jpeg(t, "MONOCHROME2")
        f += b"\0" * (len(f) % 2)
        offsets.append(len(body))
        lengths.append(len(f))
        body += item(f)
    pixel = (struct.pack("<HH2sHI", 0x7FE0, 0x0010, b"OB", 0, 0xFFFFFFFF) + item(b"") + body
             + struct.pack("<HHI", 0xFFFE, 0xE0DD, 0))
    tables = (element(0x7FE00001, "OV", struct.pack("<2Q", *offsets))
              + element(0x7FE00002, "OV", struct.pack("<2Q", *lengths)))
    group = tables + tables + pixel
    raw("dicom_eot_duplicate", ds, [encode(ds), element(0x7FE00000, "UL", struct.pack("<I", len(group))), group],
        JPEGBaseline8Bit)

    # Explicit VR big endian, with UN elements whose values are in little
    # endian (PS3.5 §6.2.2): Acquisition Matrix (US), Diffusion b-value (FD),
    # and 70 values of Real World Value LUT Data (FD): an array.
    ds = image(SECONDARY_CAPTURE, 2, 3, bits=16)
    un = (element(0x00181310, "UN", struct.pack("<4H", 0, 256, 256, 0), little=False)
          + element(0x00189087, "UN", struct.pack("<d", 1000.0), little=False)
          + element(0x00409212, "UN", struct.pack("<70d", *[k / 4 for k in range(70)]), little=False))
    pixels = ramp((2, 3), np.uint16).astype(">u2").tobytes()
    raw("dicom_un_bigendian", ds, [around(ds, un, 0x00280000, False), element(0x7FE00010, "OW", pixels, little=False)],
        ExplicitVRBigEndian)

    # Per-frame values as columns: positions (DS, every value a number: float64),
    # window centers (DS, one not a number, of the same length: their text),
    # window widths (DS, one not a number, of different lengths: a family), a frame number (IS:
    # int64), a stack position (UL, absent in one item), a datetime (DT: its
    # text), a private creator in one item only, and group lengths, layout
    # but in item 0 (a column of one row).
    n = 5
    ds = image(MULTIFRAME_GRAYSCALE, 2, 2, frames=n)
    items = b""
    for f in range(n):
        content = (element(0x00189074, "DT", b"20240101120000.%06d " % f)
                   + (element(0x00209057, "UL", struct.pack("<I", f + 1)) if f != 3 else b"")
                   + element(0x00209128, "IS", text(b"%d" % (10 * f))))
        position = element(0x00200032, "DS", text(b"-125.5\\130.25\\%d.5" % f))
        # 40.000000000000000001: no binary64
        voi = (element(0x00281050, "DS", text(b"40.00000000000000000%d" % (f == 2)))
               + element(0x00281051, "DS", text(b"400" + b"0" * f) if f != 4 else text(b"0.10000000000000001")))
        group = element(0x00289145, "SQ", item(voi))
        length = element(0x00280000, "UL", struct.pack("<I", len(group) if f else 1))  # layout but in item 0
        body = (element(0x00189114, "SQ", b"") + element(0x00209111, "SQ", item(content))
                + element(0x00209113, "SQ", item(position)) + length + group)
        if f == 1:
            body = element(0x00090010, "LO", b"VZIP") + body
        items += item(body)
    raw("dicom_per_frame_columns", ds, [encode(ds), element(0x52009230, "SQ", items),
                                        element(0x7FE00010, "OB", ramp((n, 2, 2), np.uint8).tobytes())])

    # A Basic Offset Table, and a frame of three fragments, the first empty.
    tiles = smooth(2, 8, 8, 1)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 8, frames=2)
    streams = []
    for t in tiles:
        f = jpeg(t, "MONOCHROME2")
        streams.append(f + b"\0" * (len(f) % 2))
    second = [b"", streams[1][:40], streams[1][40:]]
    body = item(streams[0]) + b"".join(item(x) for x in second)
    ds.PixelData = item(struct.pack("<2I", 0, 8 + len(streams[0]))) + body
    ds["PixelData"].is_undefined_length = True
    save("dicom_jpeg_empty_fragment", ds, JPEGBaseline8Bit)


def review4() -> None:
    """Round four (formats/dicom/spec.md §5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata>, Gathered
    sequences): any sequence of more than 64 items gathered, at any depth, of defined and
    undefined length; sparse columns; the bounds past which a sequence keeps
    its bytes; and explicit UN values gathered in explicit VR big endian."""

    def element(tag: int, vr: str, value: bytes, little: bool = True, length: int | None = None) -> bytes:
        n = len(value) if length is None else length
        o = "<" if little else ">"
        if vr in ("OB", "OD", "OF", "OL", "OV", "OW", "SQ", "SV", "UC", "UN", "UR", "UT", "UV"):
            return struct.pack(o + "HH2sHI", tag >> 16, tag & 0xFFFF, vr.encode(), 0, n) + value
        return struct.pack(o + "HH2sH", tag >> 16, tag & 0xFFFF, vr.encode(), n) + value

    def item(body: bytes, little: bool = True, undefined: bool = False) -> bytes:
        o = "<" if little else ">"
        if undefined:
            return struct.pack(o + "HHI", 0xFFFE, 0xE000, 0xFFFFFFFF) + body + struct.pack(o + "HHI", 0xFFFE, 0xE00D, 0)
        return struct.pack(o + "HHI", 0xFFFE, 0xE000, len(body)) + body

    def undefined_sequence(tag: int, items: bytes) -> bytes:
        return element(tag, "SQ", items, length=0xFFFFFFFF) + struct.pack("<HHI", 0xFFFE, 0xE0DD, 0)

    def uid(b: bytes) -> bytes:
        return b + b"\0" * (len(b) % 2)

    def raw(name: str, ds: Dataset, before: bytes, after: bytes, frames: int, syntax: UID = ExplicitVRLittleEndian,
            little: bool = True) -> None:
        """A file of `ds`'s elements, `before` them, then `after` and the pixel data."""
        meta = (element(0x00020001, "OB", b"\0\1")
                + element(0x00020002, "UI", uid(ds.SOPClassUID.encode()))
                + element(0x00020003, "UI", uid(ds.SOPInstanceUID.encode()))
                + element(0x00020010, "UI", uid(syntax.encode())))
        group = element(0x00020000, "UL", struct.pack("<I", len(meta)))
        fp = DicomBytesIO()
        fp.is_little_endian, fp.is_implicit_VR = little, False
        write_dataset(fp, ds)
        pixels = element(0x7FE00010, "OB", ramp((frames, ds.Rows, ds.Columns), np.uint8).tobytes(), little)
        (OUT / f"{name}.dcm").write_bytes(bytes(128) + b"DICM" + group + meta + before + fp.getvalue() + after + pixels)

    # Gathered sequences: Referenced Series > Referenced Instance Sequence of
    # 100 items (one value of one length, one of different lengths), whose
    # item 0 holds a sequence of 66 items (in a gathered item: not gathered
    # itself); a Source Image Sequence of undefined length of 70 items, of
    # undefined length, a private value in 10 of them (sparse); a Content
    # Sequence of 64 items (not gathered); and per-frame items, 80, with a
    # value in each and one in 3 of them (sparse).
    n = 80
    ds = image(MULTIFRAME_GRAYSCALE, 2, 2, frames=n)
    purposes = element(0x0040A170, "SQ", b"".join(item(element(0x00080100, "SH", b"P%03d " % j)) for j in range(66)))
    instances = b"".join(item(element(0x00081150, "UI", uid(b"1.2.840.10008.5.1.4.1.1.2"))
                              + element(0x00081155, "UI", uid(b"1.2.3.%d" % (7 * i)))
                              + (purposes if i == 0 else b"")) for i in range(100))
    series = element(0x00081115, "SQ", item(element(0x0008114A, "SQ", instances)
                                             + element(0x0020000E, "UI", uid(b"1.2.3.9"))))
    sources = b"".join(item(element(0x00081150, "UI", uid(b"1.2.840.10008.5.1.4.1.1.4"))
                            + element(0x00081155, "UI", uid(b"1.2.4.%d" % (100 + i)))
                            + (element(0x00090010, "LO", b"VZIP") + element(0x00091001, "OB", bytes([i, 1]))
                               if i % 7 == 0 else b""), undefined=True) for i in range(70))
    before = series + undefined_sequence(0x00082112, sources)
    content = element(0x0040A730, "SQ", b"".join(item(element(0x0040A160, "UT", b"text %02d " % j)) for j in range(64)))
    frames = b"".join(item(element(0x00209111, "SQ", item(element(0x00209057, "UL", struct.pack("<I", f + 1))))
                           + (element(0x00290010, "LO", b"VZIP") + element(0x00291001, "FD", struct.pack("<d", f / 4))
                              if f in (3, 40, 79) else b"")) for f in range(n))
    raw("dicom_gathered_sequences", ds, before, content + element(0x52009230, "SQ", frames), n)

    # Past the bounds, a sequence keeps its bytes: per-frame items with 1025
    # distinct paths; a Referenced Image Sequence of undefined length of 65
    # items, whose 64 paths of values of two lengths each are families that
    # cost more than 16 times its bytes; and a Related Series Sequence of 65
    # items whose structures are over 64 KiB (3000 elements without values).
    ds = image(MULTIFRAME_GRAYSCALE, 2, 2, frames=1)
    many = element(0x00090010, "LO", b"VZIP") + b"".join(element(0x00091000 + j, "LO", b"AB") for j in range(1025))
    ragged = b"".join(item((element(0x00091000 + i - 1, "LO", b"ABCD") if i else b"")
                           + (element(0x00091000 + i, "LO", b"AB") if i < 64 else b"")) for i in range(65))
    empty = item(b"".join(element(0x00091000 + j, "LO", b"") for j in range(3000))) + item(b"") * 64
    before = undefined_sequence(0x00081140, ragged) + element(0x00081250, "SQ", empty)
    raw("dicom_gathered_bounds", ds, before, element(0x52009230, "SQ", item(many)), 1)

    # Explicit VR big endian: a per-frame value that is UL in item 0 and an
    # explicit UN (in little endian) in item 1, so gathered as bytes; and a
    # private explicit UN value, inline.
    ds = image(MULTIFRAME_GRAYSCALE, 2, 2, frames=2)
    b = lambda tag, vr, value: element(tag, vr, value, little=False)  # noqa: E731
    first = b(0x00209111, "SQ", item(b(0x00209057, "UL", struct.pack(">I", 1)), little=False))
    second = b(0x00209111, "SQ", item(b(0x00209057, "UN", struct.pack("<I", 1)), little=False))
    private = b(0x00090010, "LO", b"VZIP") + b(0x00091001, "UN", struct.pack("<2H", 1, 2))
    raw("dicom_un_bigendian_gathered", ds, private, b(0x52009230, "SQ", item(first, False) + item(second, False)), 2,
        ExplicitVRBigEndian, little=False)


def series() -> None:
    """Stores of DICOM files (formats/dicom/spec.md §9
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#9-the-store-form>), under
    formats/dicom/series/: slices named against their order, a slide's levels, and the series that
    cannot be joined."""
    RNG.bit_generator.state = np.random.default_rng(7).bit_generator.state  # its own stream, whatever ran before
    root = paths.of("dicom_series").fixtures

    def write(name: str, key: str, ds: Dataset, syntax: UID = ExplicitVRLittleEndian) -> None:
        meta = FileMetaDataset()
        meta.MediaStorageSOPClassUID = ds.SOPClassUID
        meta.MediaStorageSOPInstanceUID = ds.SOPInstanceUID
        meta.TransferSyntaxUID = syntax
        ds.file_meta = meta
        ds.preamble = b"\0" * 128
        (root / name / key).parent.mkdir(parents=True, exist_ok=True)
        ds.save_as(root / name / key, enforce_file_format=True)

    def plane(series_uid: str, *, position: float | None = None, number: int | None = None, rows: int = 4,
              columns: int = 6, spp: int = 1, frames: int | None = None) -> Dataset:
        photometric = "RGB" if spp == 3 else "MONOCHROME2"
        ds = image(MULTIFRAME_GRAYSCALE if frames else CT, rows, columns, spp=spp, photometric=photometric,
                   bits=8 if spp == 3 else 16, frames=frames)
        ds.SeriesInstanceUID = series_uid
        ds.PixelSpacing = [0.5, 0.25]
        if position is not None:
            # tilted, so that a position is along the normal, not one coordinate
            ds.ImageOrientationPatient = [1, 0, 0, 0, 0.6, 0.8]
            ds.ImagePositionPatient = [0, -0.8 * position, 0.6 * position]
        if number is not None:
            ds.InstanceNumber = number
        shape = (*([frames] if frames else []), rows, columns, *([3] if spp == 3 else []))
        return native(ds, ramp(shape, np.uint8 if spp == 3 else np.uint16), vr="OB" if spp == 3 else "OW")

    for key, at in (("c.dcm", 0.0), ("a.dcm", 2.5), ("e.dcm", 5.0), ("b.dcm", 7.5), ("d.dcm", 10.0)):
        write("slices", key, plane("1.2.3.4", position=at))
    (root / "slices" / "notes.txt").write_text("not a DICOM file\n")
    (root / "slices" / "broken.dcm").write_bytes(b"not a DICOM file")

    for key, at in (("b.dcm", 1.0), ("a.dcm", 4.0), ("c.dcm", 0.0)):
        write("uneven_rgb", key, plane("1.2.3.5", position=at, spp=3))
    for key, number in (("x.dcm", 2), ("y.dcm", 1), ("z.dcm", 3)):
        write("numbered", key, plane("1.2.3.6", number=number))
    write("two_series", "a/1.dcm", plane("1.2.3.7", position=0.0))
    write("two_series", "a/2.dcm", plane("1.2.3.7", position=1.0))
    write("two_series", "b/1.dcm", plane("1.2.3.8"))
    for key, at in (("a.dcm", 1.0), ("b.dcm", 1.0)):
        write("repeated_position", key, plane("1.2.3.9", position=at))
    write("different_shapes", "a.dcm", plane("1.2.3.10", position=0.0))
    write("different_shapes", "b.dcm", plane("1.2.3.10", position=1.0, rows=5))
    write("multi_frame", "a.dcm", plane("1.2.3.11", position=0.0, frames=2))
    write("multi_frame", "b.dcm", plane("1.2.3.11", position=1.0, frames=2))
    write("no_order", "a.dcm", plane("1.2.3.12"))
    write("no_order", "b.dcm", plane("1.2.3.12"))
    (root / "only_broken").mkdir(parents=True, exist_ok=True)
    (root / "only_broken" / "a.dcm").write_bytes(b"not a DICOM file")

    def level(series_uid: str, height: int, width: int, kind: str = "VOLUME") -> Dataset:
        rows, columns = 4, 4
        across, down = -(-width // columns), -(-height // rows)
        ds = image(WHOLE_SLIDE, rows, columns, frames=across * down)
        ds.SeriesInstanceUID = series_uid
        ds.ImageType = ["DERIVED", "PRIMARY", kind, "NONE"]
        ds.DimensionOrganizationType = "TILED_FULL"
        ds.TotalPixelMatrixColumns, ds.TotalPixelMatrixRows = width, height
        measures = Dataset()
        measures.PixelSpacing = [0.25 * 16 / width, 0.25 * 16 / width]
        shared = Dataset()
        shared.PixelMeasuresSequence = Sequence([measures])
        ds.SharedFunctionalGroupsSequence = Sequence([shared])
        return native(ds, ramp((across * down, rows, columns), np.uint8), vr="OB")

    write("slide", "c.dcm", level("1.2.3.13", 16, 16))
    write("slide", "a.dcm", level("1.2.3.13", 8, 8))
    write("slide", "b.dcm", level("1.2.3.13", 4, 4))
    write("slide", "label.dcm", level("1.2.3.13", 8, 12, "LABEL"))
    write("slide_paths", "a.dcm", level("1.2.3.14", 8, 8))
    write("slide_paths", "b.dcm", level("1.2.3.14", 8, 8))


def rle(pixels: np.ndarray) -> bytes:
    """A DICOM RLE frame (PS3.5
    [Annex G](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_G.html)) of
    `pixels` ([rows, columns[, samples]]): one PackBits segment per byte of each sample, most
    significant first."""
    cells = pixels if pixels.ndim == 3 else pixels[..., None]
    size = cells.dtype.itemsize
    raw = cells.astype(cells.dtype.newbyteorder("<")).view(np.uint8).reshape(*cells.shape, size)
    segments = []
    for sample in range(cells.shape[2]):
        for byte in range(size - 1, -1, -1):
            segment = b"".join(_encode_row(row.tobytes()) for row in raw[:, :, sample, byte])
            segments.append(segment + b"\0" * (len(segment) % 2))
    offsets, at = [], 64
    for segment in segments:
        offsets.append(at)
        at += len(segment)
    return struct.pack("<16L", len(segments), *offsets, *[0] * (15 - len(segments))) + b"".join(segments)


def jpegls(pixels: np.ndarray, near: int | None = None) -> bytes:
    return cast("bytes", imagecodecs.jpegls_encode(pixels, level=near))


def htj2k(pixels: np.ndarray, rgb: bool | None = None, reversible: bool = True) -> bytes:
    return cast("bytes", imagecodecs.htj2k_encode(pixels, rgb=rgb, reversible=reversible,
                                                  level=None if reversible else 0.01))


def codecs_and_photometrics() -> None:
    """RLE, JPEG-LS and HTJ2K frames (formats/dicom/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>), palette images,
    native YCbCr images, and JPEG 2000 frames of YBR_FULL_422, whose chroma is subsampled. That
    frame, which imagecodecs cannot write, is from IDC's cgci_blgsp collection (CC BY 3.0):
    series b5227222-7aa4-4e15-b0b7-a822d19dd04b, instance 14d108c5-7b6f-4f85-9fac-dba4d36ea03a."""
    RNG.bit_generator.state = np.random.default_rng(16).bit_generator.state  # its own stream, whatever ran before
    pixels = ramp((3, 12, 10), np.uint16) & 0x0FFF
    ds = image(MULTIFRAME_GRAYSCALE, 12, 10, bits=16, stored=12, frames=3)
    ds.PixelData = encapsulate([rle(p) for p in pixels], has_bot=True)
    save("dicom_rle_mono16_bot", ds, RLELossless)

    ds = image(SECONDARY_CAPTURE, 8, 11)
    frame = rle(ramp((8, 11), np.uint8))
    ds.PixelData = encapsulate([frame], fragments_per_frame=2, has_bot=False)
    save("dicom_rle_mono8_fragments", ds, RLELossless)

    ds = image(MULTIFRAME_GRAYSCALE, 7, 9, photometric="MONOCHROME1", bits=16, signed=True, frames=2)
    ds.PixelData = encapsulate([rle(p) for p in ramp((2, 7, 9), np.int16)], has_bot=False)
    save("dicom_rle_signed16", ds, RLELossless)

    ds = image(MULTIFRAME_GRAYSCALE, 6, 5, bits=32, frames=2)
    ds.PixelData = encapsulate([rle(p) for p in ramp((2, 6, 5), np.uint32)], has_bot=True)
    save("dicom_rle_mono32", ds, RLELossless)

    ds = image(MULTIFRAME_GRAYSCALE, 8, 12, spp=3, photometric="RGB", frames=2)
    ds.PixelData = encapsulate([rle(p) for p in ramp((2, 8, 12, 3), np.uint8)], has_bot=True)
    save("dicom_rle_rgb8_frames", ds, RLELossless)

    ds = image(SECONDARY_CAPTURE, 8, 12, spp=3, photometric="RGB", bits=16)
    ds.PixelData = encapsulate([rle(ramp((8, 12, 3), np.uint16))], has_bot=False)
    save("dicom_rle_rgb16", ds, RLELossless)

    ds = image(SECONDARY_CAPTURE, 8, 12, spp=3, photometric="YBR_FULL")
    ds.PixelData = encapsulate([rle(ramp((8, 12, 3), np.uint8))], has_bot=False)
    save("dicom_rle_ybr_full", ds, RLELossless)

    def mono(stream: bytes, syntax: UID, name: str, **kw) -> None:
        ds = image(SECONDARY_CAPTURE, 8, 8, **kw)
        ds.PixelData = encapsulate([stream], has_bot=False)
        save(name, ds, syntax)

    pixels8 = ramp((8, 8), np.uint8)
    three_segments = rle(ramp((8, 8, 3), np.uint8))
    mono(three_segments, RLELossless, "dicom_reject_rle_segments")
    mono(struct.pack("<L", 1), RLELossless, "dicom_reject_rle_no_header")
    mono(struct.pack("<2L", 1, 32) + bytes(32), RLELossless, "dicom_reject_rle_first_offset")

    pixels = ramp((3, 12, 10), np.uint16) & 0x0FFF
    ds = image(MULTIFRAME_GRAYSCALE, 12, 10, bits=16, stored=12, frames=3)
    ds.PixelData = encapsulate([jpegls(p) for p in pixels], has_bot=True)
    save("dicom_jpegls_mono16_bot", ds, JPEGLSLossless)

    ds = image(MULTIFRAME_GRAYSCALE, 12, 10, bits=16, signed=True, frames=2)
    ds.PixelData = encapsulate([jpegls(p.view(np.uint16)) for p in ramp((2, 12, 10), np.int16)], has_bot=False)
    save("dicom_jpegls_signed16", ds, JPEGLSLossless)

    ds = image(SECONDARY_CAPTURE, 16, 16)
    ds.PixelData = encapsulate([jpegls(smooth(1, 16, 16, 1)[0], near=2)], has_bot=False)
    save("dicom_jpegls_near_mono8", ds, JPEGLSNearLossless)

    ds = image(SECONDARY_CAPTURE, 8, 12, spp=3, photometric="RGB")
    ds.PixelData = encapsulate([jpegls(ramp((8, 12, 3), np.uint8))], has_bot=False)
    save("dicom_jpegls_rgb", ds, JPEGLSLossless)

    ds = image(SECONDARY_CAPTURE, 8, 12, spp=3, photometric="YBR_FULL")
    ds.PixelData = encapsulate([jpegls(ramp((8, 12, 3), np.uint8))], has_bot=False)
    save("dicom_jpegls_ybr_full", ds, JPEGLSLossless)

    mono(jpeg(smooth(1, 8, 8, 1)[0], "MONOCHROME2"), JPEGLSLossless, "dicom_reject_jpegls_baseline")
    mono(jpegls(ramp((8, 8, 3), np.uint8)), JPEGLSLossless, "dicom_reject_jpegls_components")
    mono(jpegls(ramp((8, 8), np.uint16) | 0x0FFF), JPEGLSLossless, "dicom_reject_jpegls_precision")
    signed = ramp((8, 8), np.uint16) & 0x0FFF
    mono(jpegls(signed, near=None)[:0] + _jpegls_precision(jpegls(signed), 12), JPEGLSLossless,
         "dicom_reject_jpegls_signed_precision", bits=16, stored=12, signed=True)
    mono(jpegls(ramp((9, 8), np.uint8)), JPEGLSLossless, "dicom_reject_jpegls_shape")
    stream = jpegls(pixels8)
    mono(stream[: stream.index(b"\xff\xda")] + b"\xff\xd9", JPEGLSLossless, "dicom_reject_jpegls_no_scan")

    pixels = ramp((2, 12, 10), np.uint16) & 0x0FFF
    ds = image(MULTIFRAME_GRAYSCALE, 12, 10, bits=16, stored=12, frames=2)
    ds.PixelData = encapsulate([htj2k(p) for p in pixels], has_bot=True)
    save("dicom_htj2k_mono16_bot", ds, HTJ2KLossless)

    ds = image(SECONDARY_CAPTURE, 12, 10, bits=16, signed=True)
    ds.PixelData = encapsulate([htj2k(ramp((12, 10), np.int16))], has_bot=False)
    save("dicom_htj2k_signed16", ds, HTJ2KLosslessRPCL)

    ds = image(SECONDARY_CAPTURE, 16, 16, spp=3, photometric="YBR_RCT")
    ds.PixelData = encapsulate([htj2k(ramp((16, 16, 3), np.uint8), rgb=True)], has_bot=False)
    save("dicom_htj2k_rgb_rct", ds, HTJ2KLossless)

    ds = image(SECONDARY_CAPTURE, 16, 16, spp=3, photometric="RGB")
    ds.PixelData = encapsulate([htj2k(ramp((16, 16, 3), np.uint8), rgb=False)], has_bot=False)
    save("dicom_htj2k_rgb_no_transform", ds, HTJ2KLossless)

    ds = image(SECONDARY_CAPTURE, 16, 16, spp=3, photometric="YBR_ICT")
    ds.PixelData = encapsulate([htj2k(smooth(1, 16, 16, 3)[0], rgb=True, reversible=False)], has_bot=False)
    save("dicom_htj2k_rgb_ict", ds, HTJ2K)

    def palette_image(rows: int = 6, columns: int = 8, *, bits: int = 8, **kw) -> Dataset:
        ds = image(SECONDARY_CAPTURE, rows, columns, photometric="PALETTE COLOR", bits=bits, **kw)
        ramps = {"Red": np.arange(256), "Green": 255 - np.arange(256), "Blue": np.arange(256) // 2}
        for color, values in ramps.items():
            setattr(ds, f"{color}PaletteColorLookupTableDescriptor", [256, 0, 16])
            setattr(ds, f"{color}PaletteColorLookupTableData", (values * 257).astype("<u2").tobytes())
        return ds

    def palette_bytes(ds: Dataset) -> None:
        for color in ("Red", "Green", "Blue"):
            ds[f"{color}PaletteColorLookupTableData"].VR = "OW"

    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    palette_bytes(ds)
    save("dicom_palette_native8", ds, ExplicitVRLittleEndian)

    # an implicit file, of 16-bit indices and two entries past the first mapped value 10
    ds = palette_image(bits=16)
    for color in ("Red", "Green", "Blue"):
        setattr(ds, f"{color}PaletteColorLookupTableDescriptor", [4, 10, 16])
        setattr(ds, f"{color}PaletteColorLookupTableData", struct.pack("<4H", 0, 1000, 2000, 65535))
    save("dicom_palette_first_mapped", native(ds, 10 + ramp((6, 8), np.uint16) % 4), ImplicitVRLittleEndian)

    # entries of one byte each, in OB
    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    for color in ("Red", "Green", "Blue"):
        setattr(ds, f"{color}PaletteColorLookupTableDescriptor", [256, 0, 8])
        setattr(ds, f"{color}PaletteColorLookupTableData", np.arange(256, dtype=np.uint8).tobytes())
        ds[f"{color}PaletteColorLookupTableData"].VR = "OB"
    save("dicom_palette_entries_of_bytes", ds, ExplicitVRLittleEndian)

    ds = palette_image()
    palette_bytes(ds)
    ds.PixelData = encapsulate([rle(ramp((6, 8), np.uint8))], has_bot=False)
    save("dicom_palette_rle", ds, RLELossless)

    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    palette_bytes(ds)
    del ds.RedPaletteColorLookupTableData
    ds.SegmentedRedPaletteColorLookupTableData = bytes(8)
    save("dicom_palette_segmented", ds, ExplicitVRLittleEndian)
    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    del ds.GreenPaletteColorLookupTableData
    save("dicom_reject_palette_no_tables", ds, ExplicitVRLittleEndian)
    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    ds.BluePaletteColorLookupTableDescriptor = [128, 0, 16]
    save("dicom_reject_palette_descriptors_differ", ds, ExplicitVRLittleEndian)
    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    ds.GreenPaletteColorLookupTableData = bytes(2)
    save("dicom_reject_palette_lengths_differ", ds, ExplicitVRLittleEndian)
    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    for color in ("Red", "Green", "Blue"):
        setattr(ds, f"{color}PaletteColorLookupTableData", bytes(2))
    save("dicom_reject_palette_short", ds, ExplicitVRLittleEndian)
    ds = native(palette_image(), ramp((6, 8), np.uint8), vr="OB")
    for color in ("Red", "Green", "Blue"):
        setattr(ds, f"{color}PaletteColorLookupTableDescriptor", [256, 0, 12])
    save("dicom_reject_palette_bits", ds, ExplicitVRLittleEndian)
    ds = image(SECONDARY_CAPTURE, 6, 8, photometric="PALETTE COLOR", bits=32)
    save("dicom_reject_palette_depth", native(ds, ramp((6, 8), np.uint32)), ExplicitVRLittleEndian)

    ds = image(MULTIFRAME_GRAYSCALE, 5, 7, spp=3, photometric="YBR_FULL", frames=2, planar=1)
    save("dicom_ybr_full_planar_frames", native(ds, ramp((2, 5, 7, 3), np.uint8), vr="OB"), ExplicitVRLittleEndian)

    frame = (Path(__file__).parent / "frame_ybr_422.j2k").read_bytes()
    ds = image(MULTIFRAME_GRAYSCALE, 240, 240, spp=3, photometric="YBR_FULL_422", frames=2)
    ds.PixelData = encapsulate([frame, frame], has_bot=True)
    save("dicom_j2k_ybr_422", ds, JPEG2000)
    ds = image(SECONDARY_CAPTURE, 16, 16, spp=3, photometric="YBR_FULL_422")
    ds.PixelData = encapsulate([j2k(ramp((16, 16, 3), np.uint8), mct=False)], has_bot=False)
    save("dicom_reject_j2k_ybr_422_not_subsampled", ds, JPEG2000)


def _jpegls_precision(stream: bytes, precision: int) -> bytes:
    """`stream` with its frame header's precision set: its header alone, which is all the
    profile reads."""
    at = stream.index(b"\xff\xf7")
    return stream[: at + 4] + bytes([precision]) + stream[at + 5 :]


def packed_bits(pixels: np.ndarray) -> bytes:
    """`pixels` of 0 and 1 as one run of bits, least significant first, padded to an even length
    (PS3.5 [8.1.1](https://dicom.nema.org/medical/dicom/current/output/chtml/part05/chapter_8.html#sect_8.1.1))."""
    raw = np.packbits(pixels.astype(np.uint8).reshape(-1), bitorder="little").tobytes()
    return raw + (b"\0" if len(raw) % 2 else b"")


def one_bit() -> None:
    """Bits Allocated 1, as segmentations write it: frames that start on a byte, each a chunk,
    and frames that do not, one chunk (formats/dicom/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>)."""
    RNG.bit_generator.state = np.random.default_rng(8).bit_generator.state  # its own stream, whatever ran before

    def bits(rows: int, columns: int, frames: int | None = None, **kw) -> Dataset:
        ds = image(SEGMENTATION, rows, columns, bits=1, stored=1, frames=frames, **kw)
        ds.PixelData = packed_bits(RNG.integers(0, 2, size=(frames or 1, rows, columns), dtype=np.uint8))
        ds["PixelData"].VR = "OB"
        return ds

    save("dicom_bits1_frames_on_bytes", bits(4, 8, 3), ExplicitVRLittleEndian)
    save("dicom_bits1_frames_off_bytes", bits(5, 3, 3), ExplicitVRLittleEndian)
    save("dicom_bits1_one_frame", bits(5, 3), ExplicitVRLittleEndian)
    save("dicom_bits1_inverted_implicit", bits(4, 4, 2, photometric="MONOCHROME1"), ImplicitVRLittleEndian)
    save("dicom_bits1_big_endian_ob", bits(4, 8, 2), ExplicitVRBigEndian)

    ds = bits(4, 8, 2)
    ds["PixelData"].VR = "OW"
    save("dicom_reject_bits1_big_endian_ow", ds, ExplicitVRBigEndian)
    ds = bits(4, 8, 2)
    ds.PixelData = ds.PixelData[:4]
    save("dicom_reject_bits1_short", ds, ExplicitVRLittleEndian)
    ds = bits(5, 3, 3)
    ds.PixelData = ds.PixelData[:4]
    save("dicom_reject_bits1_short_off_bytes", ds, ExplicitVRLittleEndian)
    ds = bits(4, 8, 2)
    ds.PixelRepresentation = 1
    save("dicom_reject_bits1_signed", ds, ExplicitVRLittleEndian)
    ds = image(SECONDARY_CAPTURE, 4, 8, spp=3, photometric="RGB", bits=1, stored=1)
    ds.PixelData = bytes(12)
    ds["PixelData"].VR = "OB"
    save("dicom_reject_bits1_samples", ds, ExplicitVRLittleEndian)
    ds = image(WHOLE_SLIDE, 4, 8, bits=1, stored=1, frames=1)
    ds.DimensionOrganizationType = "TILED_FULL"
    ds.TotalPixelMatrixColumns, ds.TotalPixelMatrixRows = 8, 4
    ds.PixelData = bytes(4)
    ds["PixelData"].VR = "OB"
    save("dicom_reject_bits1_whole_slide", ds, ExplicitVRLittleEndian)
    ds = bits(4, 8, 2)
    ds.PixelData = encapsulate([bytes(4), bytes(4)], has_bot=False)
    save("dicom_reject_bits1_jpeg2k", ds, JPEG2000Lossless)


def lossless() -> None:
    """Lossless JPEG, Process 14 (1.2.840.10008.1.2.4.57) and its selection value 1
    (1.2.840.10008.1.2.4.70): frames whose markers up to the first SOS the profile reads
    (formats/dicom/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>), and the
    streams it rejects, those imagecodecs' lossless JPEG decoder reads wrongly among them."""
    pixels = ramp((3, 12, 10), np.uint16) & 0x0FFF
    ds = image(MULTIFRAME_GRAYSCALE, 12, 10, bits=16, stored=12, frames=3)
    ds.PixelData = encapsulate([ljpeg(p, 12) for p in pixels], has_bot=True)
    save("dicom_ljpeg_mono16_bot", ds, JPEGLosslessSV1)

    pixels = ramp((2, 9, 11), np.int16)
    ds = image(MULTIFRAME_GRAYSCALE, 9, 11, photometric="MONOCHROME1", bits=16, signed=True, frames=2)
    ds.PixelData, ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths = encapsulate_extended(
        [ljpeg(p, 16, predictor=6) for p in pixels])
    save("dicom_ljpeg_signed16_eot", ds, JPEGLossless)

    pixels = ramp((2, 8, 12, 3), np.uint8)
    ds = image(MULTIFRAME_GRAYSCALE, 8, 12, spp=3, photometric="RGB", frames=2)
    ds.PixelData = encapsulate([ljpeg(p, 8) for p in pixels], fragments_per_frame=2, has_bot=True)
    save("dicom_ljpeg_rgb_fragments_bot", ds, JPEGLosslessSV1)

    # One frame in fragments of 8 bytes, so that its markers run over several
    pixels = ramp((8, 8), np.uint8)
    ds = image(SECONDARY_CAPTURE, 8, 8)
    stream = ljpeg(pixels, 8, predictor=7)
    ds.PixelData = encapsulate([stream], fragments_per_frame=-(-len(stream) // 8), has_bot=False)
    save("dicom_ljpeg_mono8_split_header", ds, JPEGLossless)

    def mono(stream: bytes, **kw) -> Dataset:
        ds = image(SECONDARY_CAPTURE, 8, 8, **kw)
        ds.PixelData = encapsulate([stream], has_bot=False)
        return ds

    pixels = ramp((8, 8), np.uint8)
    save("dicom_reject_ljpeg_point_transform", mono(_scan_header(ljpeg(pixels, 8), 1, 1)), JPEGLossless)
    restart = struct.pack(">HHH", 0xFFDD, 4, 8)  # DRI: a restart every 8 samples, a row
    save("dicom_reject_ljpeg_restart", mono(_segment_before_sos(ljpeg(pixels, 8), restart)), JPEGLosslessSV1)
    save("dicom_reject_ljpeg_baseline", mono(jpeg(smooth(1, 8, 8, 1)[0], "MONOCHROME2")), JPEGLosslessSV1)
    signed = ramp((8, 8), np.int16) & 0x0FFF  # 12-bit patterns, which no decoder sign-extends
    save("dicom_reject_ljpeg_signed_precision", mono(ljpeg(signed, 12), bits=16, stored=12, signed=True),
         JPEGLosslessSV1)
    ds = image(SECONDARY_CAPTURE, 8, 8, spp=3, photometric="YBR_FULL")
    ds.PixelData = encapsulate([ljpeg(ramp((8, 8, 3), np.uint8), 8)], has_bot=False)
    save("dicom_reject_ljpeg_ybr", ds, JPEGLosslessSV1)
    save("dicom_reject_ljpeg_predictor", mono(_scan_header(ljpeg(pixels, 8), 3, 0)), JPEGLossless)
    save("dicom_reject_ljpeg_components", mono(ljpeg(ramp((8, 8, 3), np.uint8), 8)), JPEGLosslessSV1)
    save("dicom_reject_ljpeg_precision", mono(ljpeg(ramp((8, 8), np.uint16) & 0x0FFF, 12)), JPEGLosslessSV1)
    stream = ljpeg(pixels, 8)
    save("dicom_reject_ljpeg_no_scan", mono(stream[: stream.index(b"\xff\xda")] + b"\xff\xd9"), JPEGLosslessSV1)


def j2k_frames() -> None:
    """JPEG 2000 and HTJ2K frames whose SIZ does not match the attributes (formats/dicom/spec.md §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>), which a decoder
    gives other values than the image's."""
    RNG.bit_generator.state = np.random.default_rng(17).bit_generator.state  # its own stream, whatever ran before

    def one(stream: bytes, name: str, syntax: UID = JPEG2000Lossless, **kw) -> None:
        ds = image(SECONDARY_CAPTURE, 8, 8, **kw)
        ds.PixelData = encapsulate([stream], has_bot=False)
        save(name, ds, syntax)

    def encoded(pixels: np.ndarray, bits: int | None = None) -> bytes:
        j = imagecodecs.jpeg2k_encode(pixels, level=0, codecformat="J2K", reversible=True, mct=False,
                                      bitspersample=bits)
        return cast("bytes", j)

    one(bytes(16), "dicom_reject_j2k_not_codestream")
    one(encoded(ramp((8, 8, 3), np.uint8)), "dicom_reject_j2k_components")
    rgb = bytearray(encoded(ramp((8, 8, 3), np.uint8)))
    rgb[45] |= 0x80  # the second component's Ssiz: signed
    one(bytes(rgb), "dicom_reject_j2k_mixed_signs", spp=3, photometric="RGB")
    one(encoded(ramp((8, 8), np.uint16)), "dicom_reject_j2k_precision")
    one(encoded(ramp((8, 8), np.int16)), "dicom_reject_j2k_signed_stream", bits=16)
    one(encoded(ramp((8, 8), np.uint16) & 0x0FFF, 12), "dicom_reject_j2k_unsigned_stream_signed_pixels",
        bits=16, stored=12, signed=True)
    one(htj2k(ramp((8, 8), np.int16)), "dicom_reject_htj2k_signed_stream", HTJ2KLossless, bits=16)
    wide = bytearray(encoded(ramp((8, 8, 3), np.uint16)))
    wide[45] = wide[48] = 11  # the second and third components' Ssiz: unsigned, of 12 bits
    one(bytes(wide), "dicom_reject_j2k_unsigned_component_signed_pixels", bits=16, spp=3, photometric="RGB",
        signed=True)


if __name__ == "__main__":
    main()
    later()
    reconstruction()
    review()
    review2()
    review3()
    review4()
    lossless()
    one_bit()
    codecs_and_photometrics()
    series()
    j2k_frames()
