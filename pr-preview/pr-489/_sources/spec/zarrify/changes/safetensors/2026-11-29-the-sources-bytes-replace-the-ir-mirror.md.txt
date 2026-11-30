Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/safetensors.md](../../../../design/source-models/safetensors.md)). A
file's bytes are referenced whole at `refkv_source/file`, the root's `source` gives the file's
`size`, and only the root declares the convention ([§1](../../safetensors.md#1-declaration),
[§5](../../safetensors.md#5-source-metadata)). In the store form, every object that is not empty
is referenced whole at `refkv_source/objects/<k>`, the presented shards and the JSON documents
among them, and `refkv_source`'s source metadata is `empty` and `ignored`, each only when it is
not empty ([§9.4](../../safetensors.md#94-chunks-and-sources),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
