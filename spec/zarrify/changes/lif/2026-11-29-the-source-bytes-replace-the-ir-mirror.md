Changed 2026-11-29: the file's IR mirror leaves `refkv_source`; the hierarchy references a LIF,
LOF or LIFEXT file's bytes whole at `refkv_source/file`, and the root's `source` gives the file's
size as `size`; a LAS X project has each document and LOF at `refkv_source/objects/<k>`, and
`refkv_source` declares the convention only when it records an `empty` key
([§5](../../../../formats/lif/spec.md#5-source-metadata), [§8.2](../../../../formats/lif/spec.md#82-the-siblings),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
