"""Inputs only refkv's output rejects (design/ARCHITECTURE.md §7
<https://github.com/d-v-b/refkv/blob/main/design/ARCHITECTURE.md#7-repository-layout>, "Which way code
depends"): a parser refuses only what its format forbids or the IR cannot describe, so `read` gives
the IR of each, a file's or a store's, and `project` and `zarrify` reject it with the convention's
message."""

import re

import paths
import pytest

from refkv.build import project, read
from refkv.zarrify import Rejected, zarrify

CASES = [
    # a file run's (formats/nifti/spec.md §7.1
    # <https://github.com/d-v-b/refkv/blob/main/formats/nifti/spec.md#71-header>)
    ("nifti/nifti_reject_dim6.nii", "dimensions 6 and 7 must have size 1"),
    ("nifti/nifti_reject_rgb_5d.nii", "color data with a fifth dimension"),
    # (formats/nd2/spec.md §7.2 <https://github.com/d-v-b/refkv/blob/main/formats/nd2/spec.md#72-rejection>)
    ("nd2/nd2_reject_too_many_components.nd2", 'more than 1024 components (limit "nd2.components")'),
    ("nd2/nd2_reject_two_time_loops.nd2", "repeated loop kinds"),
    ("nd2/nd2_reject_positions.nd2", 'more than 65536 positions (limit "nd2.positions")'),
    ("nd2/nd2_reject_position_channels.nd2",
     'more than 1048576 positions x components (limit "nd2.position_channels")'),
    # (formats/ims/spec.md §7.7 <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#77-rejection>)
    ("ims/ims_reject_blosc.ims", "unsupported HDF5 filters [32001]"),
    ("ims/ims_reject_fletcher32_first.ims", "unsupported HDF5 filters [3, 1]"),
    ("ims/ims_reject_float64.ims", "unsupported HDF5 datatype (class 1, 8 bytes)"),
    ("ims/ims_reject_dtype_mismatch.ims", "the datasets have different data types"),
    ("ims/ims_reject_size_mismatch.ims", "the datasets of level 0 differ in size, chunk shape or filters"),
    ("ims/ims_reject_chunk_mismatch.ims", "the datasets of level 0 differ in size, chunk shape or filters"),
    ("ims/ims_reject_z_levels.ims", "a level has more than one z plane, and level 0 has one"),
    ("ims/ims_reject_raw_edges_image.ims", "a chunk's filter mask is not 0"),
    # store runs' (formats/nrrd/spec.md §8.2
    # <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#82-the-fields>, formats/vsi/spec.md §9.3
    # <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#93-tiles-and-levels>)
    ("nrrd/nrrd_reject_one_axis.nrrd", "the image needs 2 or 3 spatial axes"),
    ("nrrd/nrrd_reject_two_channel_axes.nrrd", "the image has at most one channel axis"),
    ("vsi/vsi_reject_dimension_unknown.vsi", "coordinate 2 (phase) has 2 values, which the layout cannot place"),
    ("vsi/vsi_reject_samples_channels.vsi", "3 samples per pixel and 2 channels"),
    ("vsi/vsi_reject_second_c_dimension.vsi", "coordinate 3 is a second c dimension, of 2 values"),
    ("vsi/vsi_reject_undescribed_coordinate.vsi", "coordinate 2 (no dimension) has 2 values"),
    # (formats/safe/spec.md §8.5
    # <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#85-rejection-and-limits>)
    ("safe/safe_reject_bad_band_name", 'the band name "B-1" of "T32TNS_20240103T101329_B-1" is not ASCII letters'),
    ("safe/safe_reject_duplicate_band_name", "two band files at 60 m have the band name B01"),
    ("safe/safe_reject_tail_too_long", "the empty tiles of a chunk of tile 15 would take more than 4096 bytes"),
    ("safe/safe_reject_tails_over_band_size", "would take 4342 bytes, more than the band file's 3116"),
    # (formats/mp4/spec.md §8.1 <https://github.com/d-v-b/refkv/blob/main/formats/mp4/spec.md#81-boxes>)
    ("mp4/edge_reject_mp4_h264_untimed.mp4", "track 1 (avc1): its stts box and track fragments do not give each"),
    ("mp4/edge_reject_mp4_mjpeg_untimed.mp4", "track 1 (mp4v): its stts box and track fragments do not give each"),
    ("mp4/mp4_reject_hevc_444_only.mp4", "track 1 (hvc1): HEVC with chroma format 3 and bit depth 8 is not supported"),
    ("mp4/mov_reject_mjpeg_cmyk.mov", "track 1 (jpeg): JPEG of 4 components is not supported"),
    # (formats/mrc/spec.md §8.4 <https://github.com/d-v-b/refkv/blob/main/formats/mrc/spec.md#84-gzipped-files>)
    ("mrc/mrc_reject_gzip_int4_odd_width.mrc.gz", "a gzipped file of 4-bit values and odd nx = 3, whose rows"),
]


@pytest.mark.parametrize(("key", "reason"), CASES)
def test_an_input_only_refkvs_output_rejects_is_read(key, reason):
    path = paths.fixture(key)
    with read(path) as parsed:
        assert len(parsed.ir) > 0
        for _ in range(2):
            with pytest.raises(Rejected, match=re.escape(reason)):
                project(parsed)
    with pytest.raises(Rejected, match=re.escape(reason)):
        zarrify(str(path))
