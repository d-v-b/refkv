"""The Zarr v3 convention's source metadata (formats/zarr3/spec.md), for
tools/generate_schemas.py."""

SCHEMA = {"anyOf": [
    {
        "type": "object",
        "description": "A node's (formats/zarr3/spec.md §4 <https://github.com/d-v-b/refkv/blob/main/formats/zarr3/spec.md#4-source-metadata>)",
        "properties": {
            "attributes": {"type": "object", "minProperties": 1,
                           "description": "The attributes moved out of the node's place: refkv_zarrified, and a "
                                          "zarr_conventions that is not a nonempty array of other CMOs"},
            "not_presented": {"type": "array", "minItems": 1, "items": {
                "type": "object",
                "properties": {"path": {"type": "string"}, "reason": {"type": "string"}},
                "required": ["path", "reason"],
                "additionalProperties": False,
            }, "description": "The root's: the nodes left out, and why"},
        },
        "minProperties": 1,
        "additionalProperties": False,
    },
]}
