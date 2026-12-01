"""The DICOM convention's source metadata (formats/dicom/spec.md), for
tools/generate_schemas.py."""

# A byte range of the file, which `refkv_source/file` references whole (formats/dicom/spec.md §5.2
# <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#52-the-datasets-as-json>)
BULK_DATA = "^refkv_source/file\\?offset=(0|[1-9][0-9]*)&length=[1-9][0-9]*$"

# A dataset in the DICOM JSON Model (PS3.18 §F.2), as formats/dicom/spec.md §5
# <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#5-source-metadata> writes it.
DEFS = {
    "dataset": {
        "type": "object",
        "properties": {
            "duplicates": {
                "type": "array",
                "description": "The later elements with a tag already in the dataset, in file order",
                "items": {
                    "type": "object",
                    "patternProperties": {"^[0-9A-F]{8}$": {"$ref": "#/$defs/attribute"}},
                    "additionalProperties": False,
                    "minProperties": 1,
                    "maxProperties": 1,
                },
            },
        },
        "patternProperties": {"^[0-9A-F]{8}$": {"$ref": "#/$defs/attribute"}},
        "additionalProperties": False,
    },
    "attribute": {
        "type": "object",
        "properties": {
            "vr": {"type": "string", "pattern": "^[A-Z]{2}$"},
            "Value": {"type": "array"},
            "InlineBinary": {"type": "string", "contentEncoding": "base64"},
            "BulkDataURI": {"type": "string", "pattern": BULK_DATA,
                            "description": "refkv_source/file?offset=<o>&length=<n>: the value's bytes in the file"},
            "Structures": {"type": "array", "items": {"$ref": "#/$defs/dataset"},
                           "description": "A gathered sequence's distinct item structures (its items are the IR's "
                                          "elements <its path>/<index>)"},
            "Gathered": {"const": True,
                         "description": "A value in an item of a gathered sequence: the IR's element <the "
                                        "sequence's path>/<item index>/<path within the item>"},
            "LittleEndian": {"const": True,
                             "description": "An explicit UN value in explicit VR big endian, whose bytes are in "
                                            "little endian"},
        },
        "required": ["vr"],
        "maxProperties": 3,
        "additionalProperties": False,
    },
}

SCHEMA = {"anyOf": [{
    "type": "object",
    "description": "The root's (formats/dicom/spec.md §5.1 <https://github.com/d-v-b/refkv/blob/main/formats/dicom/spec.md#51-the-root>)",
    "properties": {
        "preamble": {"type": "string", "contentEncoding": "base64",
                     "description": "The 128-byte preamble, unless all zero"},
        "meta": {"$ref": "#/$defs/dataset",
                 "description": "The File Meta Information, without its large attributes (in the file only)"},
        "dataset": {"$ref": "#/$defs/dataset",
                    "description": "The dataset, without the per-frame groups and the large attributes (in the file "
                                   "only)"},
        "pixel_extra": {"type": "string", "pattern": BULK_DATA,
                        "description": "refkv_source/file?offset=<o>&length=<n>: the native pixel data after the "
                                       "frames"},
        "pixel_unreferenced": {"const": True,
                               "description": "Whether the Extended Offset Table skips pixel data"},
        "pixel_unreferenced_headers": {"const": True,
                                       "description": "Whether the skipped pixel data also hold the frames' item "
                                                      "headers"},
        "pixel_fragments": {"const": True,
                            "description": "Whether a frame has more than one fragment"},
        "pixel_offset_table": {"const": True, "description": "Whether the Basic Offset Table is not empty"},
        "palette": {"type": "object",
                    "properties": {"path": {"const": "palette"}, "first_mapped": {"type": "integer"},
                                   "bits": {"type": "integer", "minimum": 1}},
                    "required": ["path", "first_mapped", "bits"], "additionalProperties": False,
                    "description": "The palette array's path, its first mapped value and its entries' bits"},
        "trailing": {"type": "string", "pattern": BULK_DATA,
                     "description": "refkv_source/file?offset=<o>&length=<n>: the bytes after the last element"},
    },
    "required": ["meta", "dataset"],
    "additionalProperties": False,
},
]}
