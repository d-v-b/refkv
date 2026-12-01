"""The OME-Zarr convention's source metadata (formats/ome-zarr/spec.md), for
tools/generate_schemas.py."""

SCHEMA = {"anyOf": [
    {
        "type": "object",
        "description": "A node's (formats/ome-zarr/spec.md §8 <https://github.com/d-v-b/refkv/blob/main/formats/ome-zarr/spec.md#8-source-metadata>)",
        "properties": {
            "attributes": {"type": "object", "minProperties": 1,
                           "description": "The node's .zattrs, without the OME members the ome object gives back"},
            "metadata": {"type": "object", "minProperties": 1,
                         "description": "The members of .zarray or .zgroup the Zarr metadata does not reproduce"},
            "unversioned": {"type": "array", "minItems": 1, "uniqueItems": True,
                            "items": {"enum": ["multiscales", "omero", "image-label", "plate", "well"]},
                            "description": "The OME members that had no version, which ome gives back as they are"},
            "not_presented": {"type": "array", "minItems": 1, "items": {
                "type": "object",
                "properties": {"path": {"type": "string"}, "reason": {"type": "string"}},
                "required": ["path", "reason"],
                "additionalProperties": False,
            }, "description": "The root's: the arrays left out, and why"},
            "not_ome": {"type": "array", "minItems": 1, "items": {
                "type": "object",
                "properties": {"path": {"type": "string"}, "reason": {"type": "string"}},
                "required": ["path", "reason"],
                "additionalProperties": False,
            }, "description": "The root's: the groups that are not OME, and why"},
        },
        "minProperties": 1,
        "additionalProperties": False,
    },
]}
