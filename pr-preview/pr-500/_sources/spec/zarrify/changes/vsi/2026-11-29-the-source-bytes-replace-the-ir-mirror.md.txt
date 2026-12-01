Changed 2026-11-29: the store IR mirror leaves `refkv_source`; the hierarchy references the
`.vsi` file and each tile file read whole at `refkv_source/objects/<k>`, so every object read has
a source, and `refkv_source` declares the convention only when it records an `empty`
key ([§6](../../../../formats/vsi/spec.md#6-source-metadata), [§9.4](../../../../formats/vsi/spec.md#94-chunks),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
