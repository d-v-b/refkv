Changed 2026-11-29: the file's IR mirror leaves `refkv_source`; the hierarchy references a file
input's bytes whole at `refkv_source/file`, and the root's `source` gives the file's size as
`size`; an input read as a store has its files at `refkv_source/objects/<k>`, and `refkv_source`
declares the convention only when it records an `empty` key
([§5](../../../../formats/tiff/spec.md#5-source-metadata), [conventions §8](../../../conventions.md#8-the-sources-bytes)).
