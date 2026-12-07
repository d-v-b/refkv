"""The DICOM IR (revision 26): the Rust parser and its schema, the image projection against
the frozen reference, the references to the file, runs of identical items and frames, the DICOM
probes of gen_probes.py at the tests' sizes, and what the profile reads since the freeze:
lossless JPEG frames and 1-bit images; every accepted fixture's pixels, read through
zarr-python, against pydicom and imagecodecs; and a deeply nested file read with dicom.max_depth
raised."""


import json
import struct
from pathlib import Path

import imagecodecs
import numpy as np
import paths
import pydicom
import pytest
from ir_helpers import REVISED, as_the_reference, zarrified
from outputs import built_in
from pydicom.data import get_testdata_file
from pydicom.encaps import encapsulate, generate_frames
from pydicom.uid import JPEG2000Lossless

from refkv import _json
from refkv._narrow import at, integer, ndarray, sequence
from refkv.build import project, read, read_source
from refkv.errors import BudgetExceeded
from refkv.zarrify import Rejected, zarrify


def pydicom_file(name: str) -> Path:
    """A test file of pydicom's."""
    path = get_testdata_file(name)
    assert isinstance(path, str), name
    return Path(path)


DICOMS = sorted(paths.of("dicom").fixtures.glob("*.dcm"))
LOSSLESS = [p for p in DICOMS if p.name.startswith("dicom_ljpeg_")]
RLE = [p for p in DICOMS if p.name.startswith("dicom_rle_")]
# pydicom's package's own RLE files, mono and RGB, 8, 16 and 32 bits, one and several frames (the
# others it downloads, as it does the corpus's: formats/dicom/conformance/corpus.txt)
RLE_TESTDATA = [pydicom_file(name) for name in (
    "MR_small_RLE.dcm", "SC_rgb_rle.dcm", "SC_rgb_rle_2frame.dcm", "SC_rgb_rle_16bit_2frame.dcm",
    "SC_rgb_rle_32bit_2frame.dcm")]
JPEGLS = [p for p in DICOMS if p.name.startswith("dicom_jpegls_")]
# and its JPEG-LS ones
JPEGLS_TESTDATA = [pydicom_file(name) for name in (
    "MR_small_jpeg_ls_lossless.dcm", "JPEGLSNearLossless_08.dcm", "JPEGLSNearLossless_16.dcm",
    "SC_rgb_jls_lossy_line.dcm", "SC_rgb_jls_lossy_sample.dcm")]
HTJ2K = [p for p in DICOMS if p.name.startswith("dicom_htj2k_")]
PALETTE_TESTDATA = [pydicom_file("examples_palette.dcm")]
YBR_FULL = [p for p in DICOMS if p.name.startswith("dicom_ybr_full_")
            or p.name in ("dicom_rle_ybr_full.dcm", "dicom_jpegls_ybr_full.dcm")]
# and the one 1-bit segmentation pydicom's package holds; the others, frames off bytes among them,
# which pydicom downloads, are in the corpus (formats/dicom/conformance/corpus.txt)
ONE_BIT = [*(p for p in DICOMS if p.name.startswith("dicom_bits1_")), pydicom_file("liver_1frame.dcm")]
# (dicom_deep_defined.dcm, whose sequences nest past dicom.max_depth, is refused since the freeze:
# test_sequences_of_defined_length_past_max_depth_are_read_with_it_raised)
PROBES = ["dicom_big_private.dcm", "dicom_chain_bot.dcm", "dicom_chain_nobot.dcm",
          "dicom_eot_many.dcm", "dicom_fragments_many.dcm", "dicom_frames_many.dcm", "dicom_items_distinct.dcm",
          "dicom_items_same.dcm", "dicom_many_elements.dcm"]


def decides_as_today(path, tmp_path):
    """The IR's output is the reference's outside refkv_source, or both reject; its IR is valid
    and covers the file, which the output references whole. The IR's output, or None when
    rejected."""
    return as_the_reference(path, tmp_path, "dicom", same_message=True)


@pytest.mark.parametrize("path", [p for p in DICOMS if p.name not in REVISED], ids=lambda p: p.name)
def test_projects_as_today(path, tmp_path):
    decides_as_today(path, tmp_path)


def test_an_is_value_past_its_limits_is_its_text():
    """An IS value of more than 12 characters or outside -2^31 to 2^31 - 1 is no valid IS (PS3.5
    Table 6.2-1): its text, as a value that is no number is (formats/dicom/spec.md §5.2
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#52-the-datasets-as-json>)."""
    _, out = built_in(str(paths.of("dicom").fixtures / "dicom_long_numbers.dcm"), "https://data.test/dicom_long_numbers.dcm")
    root = json.loads(out.bytes_entries["zarr.json"])
    assert at(root, "attributes", "refkv_zarrified", "dicom", "dataset", "00200012", "Value") == ["-" + "9" * 4999]


@pytest.mark.parametrize("path", LOSSLESS, ids=lambda p: p.name)
def test_lossless_jpeg_frames_read_as_libjpeg_turbo_decodes_them(path, tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: each
    lossless JPEG frame is a chunk of `imagecodecs_ljpeg`, and the array read through
    zarr-python is pydicom's frames decoded by libjpeg-turbo, a decoder apart from the one
    the codec calls, as the Pixel Representation reads them."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    array = root.get_array("0")
    assert at(sequence(at(array.metadata.to_dict(), "codecs"))[-1], "name") == "imagecodecs_ljpeg"
    ds = pydicom.dcmread(path)
    n = int(ds.get("NumberOfFrames", 1))
    offsets = (ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths) if "ExtendedOffsetTable" in ds else None
    frames = np.stack([imagecodecs.jpeg8_decode(f)
                       for f in generate_frames(ds.PixelData, number_of_frames=n, extended_offsets=offsets)])
    dtype = np.dtype(f"{'u' if ds.PixelRepresentation == 0 else ''}int{ds.BitsAllocated}")
    want = frames.astype(f"uint{ds.BitsAllocated}").view(dtype)
    want = want if n > 1 else want[0]
    want = np.moveaxis(want, -1, 0) if ds.SamplesPerPixel == 3 else want
    got = ndarray(array[...])
    assert got.dtype == dtype
    np.testing.assert_array_equal(got, want)


def frames_of(ds: pydicom.Dataset) -> list[bytes]:
    n = int(ds.get("NumberOfFrames", 1))
    offsets = (ds.ExtendedOffsetTable, ds.ExtendedOffsetTableLengths) if "ExtendedOffsetTable" in ds else None
    return list(generate_frames(ds.PixelData, number_of_frames=n, extended_offsets=offsets))


def image_of(frames: np.ndarray, ds: pydicom.Dataset) -> np.ndarray:
    """`frames` ([frame, row, column[, sample]]) as the array's axes: [c,] [frame,] y, x."""
    image = frames if int(ds.get("NumberOfFrames", 1)) > 1 else frames[0]
    return np.moveaxis(image, -1, 0) if ds.SamplesPerPixel == 3 else image


def dtype_of(ds: pydicom.Dataset) -> np.dtype:
    return np.dtype(f"{'u' if ds.PixelRepresentation == 0 else ''}int{ds.BitsAllocated}")


@pytest.mark.parametrize("path", [*RLE, *RLE_TESTDATA], ids=lambda p: p.name)
def test_rle_frames_read_as_pydicom_decodes_them(path, tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: each RLE
    frame is a chunk of `imagecodecs_dicomrle`, whose `dtype` is the array's, planar without a
    `transpose`, and the array is pydicom's own RLE decoder's."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    array = root.get_array("0")
    codecs = sequence(at(array.metadata.to_dict(), "codecs"))
    assert [at(c, "name") for c in codecs] == ["imagecodecs_dicomrle"]
    ds = pydicom.dcmread(path)
    assert at(codecs[-1], "configuration", "dtype") == dtype_of(ds).str
    # the frames' own data, not a conversion of them
    ds.pixel_array_options(raw=True)
    samples = [3] if ds.SamplesPerPixel == 3 else []
    want = ds.pixel_array.reshape(int(ds.get("NumberOfFrames", 1)), ds.Rows, ds.Columns, *samples)
    got = ndarray(array[...])
    assert got.dtype == dtype_of(ds)
    np.testing.assert_array_equal(got, image_of(want.astype(got.dtype), ds))


@pytest.mark.parametrize("path", [*JPEGLS, *JPEGLS_TESTDATA], ids=lambda p: p.name)
def test_jpegls_frames_read_as_imagecodecs_decodes_them(path, tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: each
    JPEG-LS frame is a chunk of `imagecodecs_jpegls`, and the array is its frames decoded, as the
    Pixel Representation reads them. Lossless ones also equal what the generator wrote, by the
    round trip test_codec_entry_points runs."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    array = root.get_array("0")
    assert at(sequence(at(array.metadata.to_dict(), "codecs"))[-1], "name") == "imagecodecs_jpegls"
    ds = pydicom.dcmread(path)
    decoded = np.stack([imagecodecs.jpegls_decode(f) for f in frames_of(ds)])
    want = decoded.astype(f"uint{ds.BitsAllocated}").view(dtype_of(ds))
    got = ndarray(array[...])
    assert got.dtype == dtype_of(ds)
    np.testing.assert_array_equal(got, image_of(want, ds))


@pytest.mark.parametrize("path", HTJ2K, ids=lambda p: p.name)
def test_htj2k_frames_read_as_imagecodecs_decodes_them(path, tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: each HTJ2K
    frame is a chunk of `imagecodecs_htj2k`, interleaved whatever the stream's own default, which
    is planar without a color transform."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    array = root.get_array("0")
    codec = sequence(at(array.metadata.to_dict(), "codecs"))[-1]
    assert at(codec, "name") == "imagecodecs_htj2k"
    ds = pydicom.dcmread(path)
    decoded = np.stack([imagecodecs.htj2k_decode(f, planar=False) for f in frames_of(ds)])
    got = ndarray(array[...])
    assert got.dtype == dtype_of(ds)
    np.testing.assert_array_equal(got, image_of(decoded.astype(got.dtype), ds))


def test_a_segmented_palette_writes_no_table(tmp_path):
    """§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>: its
    entries are commands, so the indices are the array and no array `palette` is written."""
    path = paths.of("dicom").fixtures / "dicom_palette_segmented.dcm"
    _, root, _ = zarrified(path, tmp_path, "dicom")
    ds = pydicom.dcmread(path)
    ds.pixel_array_options(raw=True)
    np.testing.assert_array_equal(ndarray(root.get_array("0")[...]), ds.pixel_array)
    assert "palette" not in root


PALETTES = [p for p in DICOMS if p.name.startswith("dicom_palette_") and "segmented" not in p.name]


@pytest.mark.parametrize("path", PALETTES + PALETTE_TESTDATA, ids=lambda p: p.name)
def test_palette_images_are_indices_and_their_tables(path, tmp_path):
    """§4.1 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#41-the-palette>: the
    array `0` is the stored indices, not colors, and the array `palette` each table's entries in
    the file, from which pydicom's `apply_color_lut` follows."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    ds = pydicom.dcmread(path)
    got = ndarray(root.get_array("0")[...])
    ds.pixel_array_options(raw=True)
    want = ds.pixel_array
    np.testing.assert_array_equal(got, want)
    table = root.get_array("palette")
    assert table.chunks == (1, table.shape[1])
    lut = ndarray(table[...])
    descriptor = ds.RedPaletteColorLookupTableDescriptor
    assert lut.shape == (3, descriptor[0] or 65536)
    assert at(root.attrs, "refkv_zarrified", "dicom", "palette") == {
        "path": "palette", "first_mapped": descriptor[1], "bits": descriptor[2]}
    for values, color in zip(lut, ("Red", "Green", "Blue"), strict=True):
        raw = ds[f"{color}PaletteColorLookupTableData"].value
        order = ">" if not ds.is_little_endian and lut.dtype.itemsize > 1 else "<"
        np.testing.assert_array_equal(values, np.frombuffer(raw, lut.dtype.newbyteorder(order), lut.shape[1]))
    omero = at(root.attrs, "ome", "omero", "channels")
    assert at(sequence(omero)[0], "label") == "index"


@pytest.mark.parametrize("path", YBR_FULL, ids=lambda p: p.name)
def test_native_ybr_full_is_its_channels_as_stored(path, tmp_path):
    """§3 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#3-the-image>: Y, Cb and Cr,
    labelled so, with no conversion to RGB."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    ds = pydicom.dcmread(path)
    if ds.file_meta.TransferSyntaxUID.is_encapsulated and "4.80" in ds.file_meta.TransferSyntaxUID:
        want = np.stack([imagecodecs.jpegls_decode(f) for f in frames_of(ds)])
    else:
        ds.pixel_array_options(raw=True)
        want = ds.pixel_array.reshape(int(ds.get("NumberOfFrames", 1)), ds.Rows, ds.Columns, 3)
    np.testing.assert_array_equal(ndarray(root.get_array("0")[...]), image_of(want, ds))
    channels = sequence(at(root.attrs, "ome", "omero", "channels"))
    assert [at(c, "label") for c in channels] == ["Y", "Cb", "Cr"]


def test_jpeg2k_ybr_422_frames_decode_to_rgb(tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: a real
    frame of YBR_FULL_422, whose chroma is half width, which OpenJPEG upsamples and converts: a
    white slide background is near white in R, G and B, where Cb and Cr would be near 128."""
    _, root, _ = zarrified(paths.of("dicom").fixtures / "dicom_j2k_ybr_422.dcm", tmp_path, "dicom")
    got = ndarray(root.get_array("0")[...])
    assert got.shape == (3, 2, 240, 240)
    assert (got.mean(axis=(1, 2, 3)) > 235).all()
    channels = sequence(at(root.attrs, "ome", "omero", "channels"))
    assert [at(c, "label") for c in channels] == ["R", "G", "B"]


@pytest.mark.parametrize("path", ONE_BIT, ids=lambda p: p.name)
def test_one_bit_frames_read_as_pydicom_reads_them(path, tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: the
    array is `bool` through `packbits`, its chunks the frames when each starts on a byte, else
    one, and what zarr-python reads is pydicom's pixel_array."""
    out, root, _ = zarrified(path, tmp_path, "dicom")
    array = root.get_array("0")
    meta = array.metadata.to_dict()
    assert at(sequence(at(meta, "codecs"))[-1], "name") == "packbits"
    ds = pydicom.dcmread(path)
    n, bits = int(ds.get("NumberOfFrames", 1)), ds.Rows * ds.Columns
    chunk_frames = 1 if bits % 8 == 0 else n
    assert array.chunks == ((chunk_frames,) if n > 1 else ()) + (ds.Rows, ds.Columns)
    assert len([k for k in out.refs if k.startswith("0/c/")]) == n // chunk_frames
    got = ndarray(array[...])
    assert got.dtype == bool
    np.testing.assert_array_equal(got, ds.pixel_array.astype(bool))


@pytest.mark.parametrize("name", PROBES)
def test_probes_decide_as_today(probes, name, tmp_path):
    decides_as_today(probes / name, tmp_path)


def test_sequences_of_defined_length_past_max_depth_are_read_with_it_raised(probes):
    """§5.2 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#52-the-datasets-as-json>:
    sequences of defined length nested 200 deep, which the profile does not walk, are refused past
    the default dicom.max_depth naming it, and read whole with it raised."""
    path = str(probes / "dicom_deep_defined.dcm")
    with pytest.raises(BudgetExceeded) as e:
        zarrify(path)
    assert e.value.limit == "dicom.max_depth"
    with read(path, limits={"dicom.max_depth": 256}) as parsed:
        assert _json.dumps(parsed.description).count('"0040A730"') == 200


def test_identical_items_and_frames_fold_into_runs(probes, tmp_path):
    # 2000 identical items, and 5000 one-byte frames: a few elements each
    for name in ("dicom_items_same.dcm", "dicom_frames_many.dcm"):
        out = decides_as_today(probes / name, tmp_path)
        assert out is not None, name
        assert integer(out.summary["elements"]) < 30, name


def test_a_value_past_the_scan_is_not_read(probes):
    # a 2 MiB private value before Pixel Data: skipped, not read
    _, out = built_in(str(probes / "dicom_big_private.dcm"), "https://data.test/a.dcm")
    assert integer(at(out.summary, "planner", "bytes")) < 300_000


def test_a_basic_offset_table_predicts_the_fragments_in_one_batch(probes):
    # 20 fragments of 70,000 bytes: one batch with the table, a batch a fragment without
    _, bot = built_in(str(probes / "dicom_chain_bot.dcm"), "https://data.test/a.dcm")
    _, chain = built_in(str(probes / "dicom_chain_nobot.dcm"), "https://data.test/a.dcm")
    assert integer(at(bot.summary, "planner", "batches")) < 8
    assert integer(at(chain.summary, "planner", "batches")) >= 20


WHOLE_SLIDE = "1.2.840.10008.5.1.4.1.1.77.1.6"
# the transfer syntaxes whose frames pydicom's pixel_array reads as stored, and the decoder of each other one
AS_STORED = {"1.2.840.10008.1.2", "1.2.840.10008.1.2.1", "1.2.840.10008.1.2.2", "1.2.840.10008.1.2.5"}
DECODERS = {"1.2.840.10008.1.2.4.57": "ljpeg", "1.2.840.10008.1.2.4.70": "ljpeg", "1.2.840.10008.1.2.4.50": "jpeg",
            **dict.fromkeys(("1.2.840.10008.1.2.4.80", "1.2.840.10008.1.2.4.81"), "jpegls"),
            **dict.fromkeys(("1.2.840.10008.1.2.4.201", "1.2.840.10008.1.2.4.202", "1.2.840.10008.1.2.4.203"), "htj2k")}


def decoded_frame(frame: bytes, ds: pydicom.Dataset) -> np.ndarray:
    """A frame of encapsulated pixel data, decoded by imagecodecs as its transfer syntax says
    (JPEG 2000 when no other): a JPEG Baseline one of three samples to RGB from the color space
    the Photometric Interpretation names, a lossless JPEG one by libjpeg-turbo, signed samples as
    their bits."""
    decoder = DECODERS.get(ds.file_meta.TransferSyntaxUID, "jpeg2k")
    if decoder == "jpeg":
        rgb = ds.SamplesPerPixel == 3
        space = ("RGB" if ds.PhotometricInterpretation == "RGB" else "YCBCR") if rgb else None
        return imagecodecs.jpeg8_decode(frame, colorspace=space, outcolorspace="RGB" if rgb else None)
    if decoder == "ljpeg":
        return imagecodecs.jpeg8_decode(frame).astype(f"uint{ds.BitsAllocated}").view(dtype_of(ds))
    if decoder == "htj2k":
        return imagecodecs.htj2k_decode(frame, planar=False)
    return imagecodecs.jpegls_decode(frame) if decoder == "jpegls" else imagecodecs.jpeg2k_decode(frame)


def pydicom_image(ds: pydicom.Dataset) -> np.ndarray:
    """The image as the profile lays it out, [c,] [frame,] y, x, a whole-slide image's tiles
    assembled into its total pixel matrix: pydicom's pixel_array of native or RLE pixel data (its
    frames as stored, without excess pixel data), else its frames decoded by imagecodecs."""
    n, rows, columns, samples = int(ds.get("NumberOfFrames", 1) or 1), ds.Rows, ds.Columns, ds.SamplesPerPixel
    dtype = np.dtype(bool) if ds.BitsAllocated == 1 else dtype_of(ds)
    if ds.file_meta.TransferSyntaxUID in AS_STORED:
        ds.pixel_array_options(raw=True)
        frames = ds.pixel_array.ravel()[: n * rows * columns * samples]
        frames = frames.reshape(n, rows, columns, *([samples] if samples > 1 else []))
    else:
        frames = np.stack([decoded_frame(f, ds) for f in frames_of(ds)])
    frames = frames.astype(dtype)
    if ds.get("SOPClassUID") != WHOLE_SLIDE:
        return image_of(frames, ds)
    height, width = ds.TotalPixelMatrixRows, ds.TotalPixelMatrixColumns
    across = -(-width // columns)
    full = np.zeros((-(-height // rows) * rows, across * columns, *frames.shape[3:]), dtype)
    for f, frame in enumerate(frames):
        r, c = divmod(f, across)
        full[r * rows:(r + 1) * rows, c * columns:(c + 1) * columns] = frame
    image = full[:height, :width]
    return np.moveaxis(image, -1, 0) if samples == 3 else image


@pytest.mark.parametrize("path", [p for p in DICOMS if "reject" not in p.name], ids=lambda p: p.name)
def test_every_image_reads_as_pydicom_and_imagecodecs_read_it(path, tmp_path):
    """§3 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#3-the-image> and §7.5
    <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: the array `0`,
    read whole through zarr-python, is the image pydicom reads, of its data type and shape, its
    encapsulated frames decoded by imagecodecs apart from the codecs the array names, and a
    whole-slide image's tiles in their places in the total pixel matrix."""
    _, root, _ = zarrified(path, tmp_path, "dicom")
    got = ndarray(root.get_array("0")[...])
    want = pydicom_image(pydicom.dcmread(path))
    assert (got.dtype, got.shape) == (want.dtype, want.shape)
    np.testing.assert_array_equal(got, want)


def test_a_frame_that_is_a_jp2_file_is_read_unchecked(tmp_path):
    """§7.5 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#75-frames>: pydicom's
    file of GDCM's, whose frame is a JP2 file, which the standard does not allow, is read as before,
    its SIZ unchecked, and its array is the image imagecodecs decodes, of pydicom's data type."""
    path = pydicom_file("GDCMJ2K_TextGBR.dcm")
    _, root, _ = zarrified(path, tmp_path, "dicom")
    got = ndarray(root.get_array("0")[...])
    want = pydicom_image(pydicom.dcmread(path))
    assert (got.dtype, got.shape) == (want.dtype, want.shape)
    np.testing.assert_array_equal(got, want)


def infinite_window(ds: pydicom.Dataset) -> None:
    """A VOI window that overflows when it is mapped back through the rescale."""
    ds.WindowCenter = ds.WindowWidth = "1e300"
    ds.RescaleSlope = "1e-300"


def many_fragments(ds: pydicom.Dataset) -> None:
    """One frame in more fragments than a chunk's reference holds."""
    # a JPEG 2000 codestream's SOC and SIZ, of one unsigned component of 16 bits, which the parser reads
    siz = b"\xff\x4f\xff\x51\x00\x29" + bytes(34) + b"\x00\x01\x0f\x01\x01\x00"
    ds.PixelData = encapsulate([siz + bytes(20_000 - len(siz))], fragments_per_frame=10_000, has_bot=False)
    ds["PixelData"].VR = "OB"
    ds.file_meta.TransferSyntaxUID = JPEG2000Lossless


@pytest.mark.parametrize(("change", "reason"), [
    (infinite_window, "the VOI window is not finite"),
    (many_fragments, "frame 0's reference payload exceeds 65519 bytes"),
])
def test_a_file_only_refkvs_output_refuses_is_read(change, reason, tmp_path):
    """§7.8 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#78-the-description>: the
    parser reads it, so `read` gives its IR; `project`, asked twice, and `zarrify` reject it, and a
    store of files records it as rejected."""
    path = tmp_path / "a.dcm"
    ds = pydicom.dcmread(pydicom_file("CT_small.dcm"))
    change(ds)
    ds.save_as(path)
    with read(path) as parsed:
        assert parsed.description["attributes"]["rows"] == ds.Rows
        assert parsed.ir.path(parsed.description["elements"]["pixel_data"]) == "dataset/7FE00010"
        for _ in range(2):
            with pytest.raises(Rejected, match=reason):
                project(parsed)
    with pytest.raises(Rejected, match=reason):
        zarrify(str(path))
    (tmp_path / "b.dcm").write_bytes(pydicom_file("CT_small.dcm").read_bytes())
    document = zarrify(f"{tmp_path}/").mapping["zarr.json"]
    assert isinstance(document, bytes)
    rejected = json.loads(document)["attributes"]["refkv_zarrified"]["dicom"]["rejected"]
    assert rejected == [{"key": "a.dcm", "reason": reason}]


def short(group: int, element: int, vr: bytes, value: bytes) -> bytes:
    """One element of a short VR in explicit VR little endian."""
    return struct.pack("<HH", group, element) + vr + struct.pack("<H", len(value)) + value


def nested(levels: int) -> bytes:
    """A file in explicit VR little endian whose Referenced Image Sequence (0008,1140) nests
    `levels` deep, an item of undefined length in each holding the next, and an image of 2 x 1
    pixels of 8 bits."""
    sequence = struct.pack("<HH", 0x0008, 0x1140) + b"SQ\0\0" + b"\xff" * 4
    item = b"\xfe\xff\x00\xe0" + b"\xff" * 4
    item_end, sequence_end = b"\xfe\xff\x0d\xe0" + bytes(4), b"\xfe\xff\xdd\xe0" + bytes(4)
    body = (sequence + item) * levels + (item_end + sequence_end) * levels
    for element, value in [(0x2, 1), (0x10, 2), (0x11, 1), (0x100, 8), (0x101, 8), (0x103, 0)]:
        body += short(0x28, element, b"US", struct.pack("<H", value))
    body += short(0x28, 0x4, b"CS", b"MONOCHROME2 ")
    body += struct.pack("<HH", 0x7FE0, 0x10) + b"OB\0\0" + struct.pack("<I", 2) + b"\x07\x09"
    return bytes(128) + b"DICM" + short(0x2, 0x10, b"UI", b"1.2.840.10008.1.2.1\0") + body


def json_reads(depth: int) -> bool:
    """Whether `json.loads` reads arrays nested `depth` deep on this interpreter."""
    try:
        json.loads("[" * depth + "]" * depth)
    except RecursionError:
        return False
    return True


# three levels of the description's JSON each, past the 10,000 nested calls CPython 3.12 gives
# `json.loads` (an interpreter whose limit is its stack's reads deeper)
LEVELS = 3_400


def test_a_deeply_nested_file_reads_with_dicom_max_depth_raised(tmp_path):
    """§7.3 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#73-datasets-and-sequences>: a file whose
    sequences nest past the default `dicom.max_depth` is refused at the default naming that budget,
    and reads with it raised: its output, and its description, whose JSON nests past what
    `json.loads` reads where its limit is CPython 3.12's."""
    path = tmp_path / "nested.dcm"
    path.write_bytes(nested(LEVELS))
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(path))
    assert e.value.limit == "dicom.max_depth"
    with read(path, limits={"dicom.max_depth": 2**62}) as parsed:
        array = project(parsed).document("0/zarr.json")
        assert (array["data_type"], array["shape"]) == ("uint8", [2, 1])
        assert parsed.description["attributes"]["rows"] == 2
        text = _json.dumps(parsed.description)
    assert text.count('"00081140"') >= LEVELS
    if not json_reads(3 * LEVELS):
        with pytest.raises(RecursionError):
            json.loads(text)
    assert _json.dumps(_json.loads(text)) == text
    # the archive reads its source again with the limit raised
    zarrify(str(path), limits={"dicom.max_depth": 2**62}).save_vzip(tmp_path / "out.vzip")
    with read_source(tmp_path / "out.vzip", limits={"dicom.max_depth": 2**62}) as again:
        assert again.description["attributes"]["rows"] == 2
