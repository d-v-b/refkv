"""Writes spec/zarrify/<profile>/schema.json for each zarrification convention.

    uv run python spec/generate_schemas.py

Each schema validates the zarr.json of one node of a zarrified hierarchy that
declares the convention (spec/zarrify/<profile>.md): the convention's
metadata object in `zarr_conventions`, the property `refkv_zarrified`, and `ome`; other
attributes are accepted and not checked. The root carries the property's provenance
members; any other node (store profiles only) carries only the profile's
source-metadata member. Each profile's member schema is its module of spec/source_metadata/
(one per profile, so that adding a profile adds a module); the profiles are the registry's
(formats/<name>/profile.json).
"""

from __future__ import annotations

import importlib
import json
import sys
from pathlib import Path

from refkv._narrow import string
from refkv.profiles import REGISTRY
from refkv.zarrify.common import CONVENTION_KEY, PROFILES, convention

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import paths

STORES = {e["name"] for e in REGISTRY if e["kind"] == "store"}


def source_metadata(name: str) -> str:
    """The dotted name of the profile `name`'s module of the package spec/source_metadata/."""
    return ".".join(paths.of(name).source_metadata.relative_to(paths.SOURCE_METADATA.parent).with_suffix("").parts)


# Each profile's source-metadata schema (README "Source metadata"), and what it adds: its module of
# spec/source_metadata/, named for it.
sys.path.insert(0, str(paths.SOURCE_METADATA.parent))
MODULES = {e["name"]: importlib.import_module(source_metadata(string(e["name"]))) for e in REGISTRY}


# The profiles that write refkv_source, every one but a dataset layout's: its source metadata records the
# keys no reference names, of a store or a file read as one, or of an archive file's listing (spec/conventions.md
# §8 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>)
SOURCES = tuple(e["name"] for e in REGISTRY if e["kind"] != "layout")
# The profiles whose input may be a file, whose root's source gives its size
FILES = tuple(e["name"] for e in REGISTRY if e["kind"] in ("file", "both"))
STORE_SOURCE_DEFS = {
    "storeSource": {
        "type": "object",
        "description": "refkv_source's: the keys its references to a store's objects, or an archive "
                       "file's entries, do not name (spec/conventions.md §8 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>)",
        "properties": {
            "empty_dirs": {"type": "array", "items": {"type": "string"}, "minItems": 1,
                           "description": "A SAFE product's empty directories (spec/zarrify/safe.md §6.3 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/safe.md#63-the-source-metadata-node>)"},
            "empty": {"type": "array", "items": {"type": "string"}, "minItems": 1,
                      "description": "The keys of the objects of size 0, in the order of their UTF-8 bytes"},
            "ignored": {"type": "array", "items": {"type": "string"}, "minItems": 1,
                        "description": "The recorded keys of the listed objects that spec/zarrify.md "
                                       "§1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>"
                                       " ignores, in the order of their UTF-8 bytes"},
        },
        "minProperties": 1,
        "additionalProperties": False,
    },
}


def schema(profile: str) -> dict:
    cmo = convention(profile)
    title = PROFILES[profile][2]
    module = MODULES[profile]
    url = getattr(module, "URL", None) or (
        {"pattern": "^[Hh][Tt][Tt][Pp][Ss]?://[^?#]*/$",
         "description": "The store URL: http or https, its path ending in /, no query or fragment"}
        if profile in STORES else {"description": "The URL of the source file"})
    source: dict[str, object] = {"url": {"type": "string", **url}}
    if profile in FILES:
        source["size"] = {"type": "integer", "minimum": 0,
                          "description":
                              "A file input's size in bytes (spec/conventions.md §8 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#8-the-sources-bytes>)"}
    root = {
        "type": "object",
        "description": "The root's property: the profile and version that produced the hierarchy, its source, "
                       "and the root's source metadata",
        "properties": {
            "profile": {"type": "string", "const": profile},
            "version": {"type": "integer", "const": PROFILES[profile][1]},
            "source": {"type": "object", "properties": source, "required": ["url"],
                       "additionalProperties": False},
            "layouts": {"type": "object", "minProperties": 1,
                        "additionalProperties": {"type": "string", "pattern": "^[^/]+(/[^/]+)*$"},
                        "description": "The other layouts of the source in this hierarchy, by name, each the path of "
                                       "its node below the root (spec/conventions.md §9 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#9-dataset-layouts>)"},
            profile: {"$ref": "#/$defs/sourceMetadata"},
        },
        "required": ["profile", "version", "source"],
        "additionalProperties": False,
    }
    node = {
        "type": "object",
        "description": "Any other node's property: its source metadata only",
        "properties": {profile: {"$ref": "#/$defs/sourceMetadata"}},
        "required": [profile],
        "additionalProperties": False,
    }
    prop = {"oneOf": [{"$ref": "#/$defs/rootProperty"}, {"$ref": "#/$defs/nodeProperty"}]}
    defs = {
        "conventionMetadata": {
            "type": "object",
            "description": f"The {title} convention's metadata object in zarr_conventions",
            "properties": {k: {"type": "string", "const": v} for k, v in cmo.items()},
            "required": list(cmo),
            "additionalProperties": False,
        },
        "rootProperty": root,
        "sourceMetadata": ({"anyOf": [module.SCHEMA, {"$ref": "#/$defs/storeSource"}]}
                           if profile in SOURCES else module.SCHEMA),
        "headerValue": {
            "description": "A translated header value (spec/conventions.md §6 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#6-source-metadata-as-json>)",
            "anyOf": [{"type": "number"}, {"$ref": "#/$defs/text"},
                      {"type": "array", "items": {"anyOf": [{"type": "number"}, {"type": "string"}]}}],
        },
        "text": {
            "description": "A text value: a string (UTF-8), or its ISO 8859-1 reading when it is not UTF-8",
            "anyOf": [{"type": "string"}, {"type": "object", "properties": {"latin1": {"type": "string"}},
                                           "required": ["latin1"], "additionalProperties": False}],
        },
    }
    if profile in SOURCES:
        defs.update(STORE_SOURCE_DEFS)
    defs.update(getattr(module, "DEFS", {}))
    defs["nodeProperty"] = node
    return {
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": cmo["schema_url"],
        "title": f"refkv {title} convention, version {PROFILES[profile][1]}",
        "description": f"The zarr.json of a node that declares the refkv {title} convention ({cmo['spec_url']})",
        "type": "object",
        "properties": {
            "zarr_format": {"type": "integer", "const": 3},
            "node_type": {"type": "string", "enum": ["group", "array"]},
            "attributes": {
                "type": "object",
                "properties": {
                    "ome": {"type": "object", "description": "OME-NGFF 0.5 metadata"},
                    "zarr_conventions": {
                        "type": "array",
                        "contains": {"$ref": "#/$defs/conventionMetadata"},
                        "minContains": 1,
                        "maxContains": 1,
                    },
                    CONVENTION_KEY: prop,
                    **getattr(module, "ATTRIBUTES", {}),
                },
                "required": ["zarr_conventions", CONVENTION_KEY],
                # other attributes: other conventions' (spec/provenance.md's, say), and the source's own
                # on an HDF5 node (spec/conventions.md §2
                # <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>)
                "additionalProperties": True,
            },
        },
        "required": ["zarr_format", "node_type", "attributes"],
        "$defs": defs,
    }


def main() -> None:
    for profile in PROFILES:
        path = paths.of(profile).schema
        path.parent.mkdir(exist_ok=True)
        path.write_text(json.dumps(schema(profile), indent=2, ensure_ascii=False) + "\n")
    print(f"wrote {len(PROFILES)} schemas")


if __name__ == "__main__":
    main()
