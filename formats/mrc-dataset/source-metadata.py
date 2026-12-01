"""The MRC dataset convention's source metadata (formats/mrc-dataset/spec.md), for
tools/generate_schemas.py."""

import source_metadata

MRC = source_metadata.of("mrc").SCHEMA

# The dataset layout of an MRC file (formats/mrc-dataset/spec.md §4
# <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#4-source-metadata>): the
# MRC convention's root metadata, member for member, on the group `dataset`.
SCHEMA = {"anyOf": [{
    **MRC["anyOf"][0],
    "description": "The dataset group's: the MRC convention's root source metadata, member for member "
                   "(formats/mrc-dataset/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/mrc-dataset/spec.md#4-source-metadata>)",
}]}
