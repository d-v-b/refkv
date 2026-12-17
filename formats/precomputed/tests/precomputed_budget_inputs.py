"""Inputs of the cases of formats/precomputed/tests/budgets.json that no fixture is: each public
function writes a Neuroglancer precomputed volume into the directory it is given and returns its path
(python/tests/ir/test_format_budgets.py, the inputs past a limit's default, `past`)."""

import json
from pathlib import Path

# the default of the precomputed profile's limit `precomputed.max_channels`
# (rust/refkv-core/src/formats/precomputed/schema.json, `limits`)
MAX_CHANNELS = 65535


def many_channels(directory: Path) -> Path:
    """A volume of one voxel of more channels than `precomputed.max_channels`' default of 65535, of
    uint8, in its one raw chunk."""
    channels = MAX_CHANNELS + 1
    volume = directory / "volume"
    (volume / "s0").mkdir(parents=True)
    scale = {"key": "s0", "size": [1, 1, 1], "chunk_sizes": [[1, 1, 1]], "resolution": [1, 1, 1],
             "voxel_offset": [0, 0, 0], "encoding": "raw"}
    (volume / "info").write_text(json.dumps({"@type": "neuroglancer_multiscale_volume", "type": "image",
                                             "data_type": "uint8", "num_channels": channels, "scales": [scale]}))
    (volume / "s0" / "0-1_0-1_0-1").write_bytes(bytes(channels))
    return volume
