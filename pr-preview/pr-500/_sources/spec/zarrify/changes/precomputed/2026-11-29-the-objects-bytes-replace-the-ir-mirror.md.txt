Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/precomputed.md](../../../../design/source-models/precomputed.md)). `info`
is now referenced whole at `refkv_source/objects/<k>`, as the other objects are
([§8](../../../../formats/precomputed/spec.md#8-other-objects),
[§11.3](../../../../formats/precomputed/spec.md#113-chunks-and-other-objects)); the empty objects' keys are
`refkv_source`'s member `empty`. `refkv_source`'s source metadata is `empty` and `ignored`, each
only when it is not empty, and no `ir`; it declares the convention only then
([§7.1](../../../../formats/precomputed/spec.md#71-the-source-metadata-node),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
