"""The PNM convention's source metadata (formats/pnm/spec.md), for tools/generate_schemas.py."""

SCHEMA = {"anyOf": [{
    "type": "object",
    "description": "The root's: the header's values and its comments "
                   "(formats/pnm/spec.md §5 <https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#5-source-metadata>)",
    "properties": {
        "magic": {"enum": ["P5", "P6"]},
        "width": {"type": "integer", "minimum": 1},
        "height": {"type": "integer", "minimum": 1},
        "maxval": {"enum": [255, 65535]},
        "comments": {
            "type": "array",
            "description": "Each comment's text, without its # and its line end, in the file's order",
            "items": {"$ref": "#/$defs/text"},
        },
    },
    "required": ["magic", "width", "height", "maxval", "comments"],
    "additionalProperties": False,
}]}
