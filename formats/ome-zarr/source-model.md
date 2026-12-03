# OME-Zarr's source model

The elements of an OME-Zarr source's IR, as refkv's parser builds them: internal, and no part of
the convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/ome_zarr/schema.json`; its roles of OME groups are checked by the OME
layer, which refkv's plan asks (`rust/refkv-core/src/formats/ome_zarr/project.rs`).

## The store IR

The store's IR is [Zarr v2's](../zarr2/source-model.md#elements), element for element (the listing, each node
document held as a value per top-level member, every other object referenced or empty). The OME
layer adds no element: what it reads is in the node documents the IR holds.
