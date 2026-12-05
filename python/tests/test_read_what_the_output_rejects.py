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
    # store runs' (formats/nrrd/spec.md §8.2
    # <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#82-the-fields>, formats/vsi/spec.md §9.3
    # <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#93-tiles-and-levels>)
    ("nrrd/nrrd_reject_one_axis.nrrd", "the image needs 2 or 3 spatial axes"),
    ("nrrd/nrrd_reject_two_channel_axes.nrrd", "the image has at most one channel axis"),
    ("vsi/vsi_reject_dimension_unknown.vsi", "coordinate 2 (phase) has 2 values, which the layout cannot place"),
    ("vsi/vsi_reject_samples_channels.vsi", "3 samples per pixel and 2 channels"),
    ("vsi/vsi_reject_second_c_dimension.vsi", "coordinate 3 is a second c dimension, of 2 values"),
    ("vsi/vsi_reject_undescribed_coordinate.vsi", "coordinate 2 (no dimension) has 2 values"),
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
