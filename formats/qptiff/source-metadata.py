"""The QPTIFF convention's source metadata (formats/qptiff/spec.md), for
tools/generate_schemas.py."""

SCHEMA = {"anyOf": [
    {
        "type": "object",
        "description": "The root's: the file's byte order and variant (formats/qptiff/spec.md §5 <https://github.com/d-v-b/refkv/blob/main/formats/qptiff/spec.md#5-source-metadata>)",
        "properties": {"byte_order": {"enum": ["little", "big"]}, "bigtiff": {"type": "boolean"}},
        "required": ["byte_order", "bigtiff"],
        "additionalProperties": False,
    },
]}
