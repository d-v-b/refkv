Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/n5.md](../../../../design/source-models/n5.md)). Every object that is not
empty and not a chunk's, the nodes' `attributes.json` among them, is referenced whole at
`refkv_source/objects/<k>`; the keys of the empty objects are `refkv_source`'s member `empty`, and
its source metadata is `{"empty": E, "ignored": K}`, each member only when it is not empty, with no
`ir`, so `refkv_source` is written only when it has one ([§6](../../../../formats/n5/spec.md#6-other-objects),
[conventions §8](../../../conventions.md#8-the-sources-bytes)). The escaping of the objects' keys
moved to [conventions §8](../../../conventions.md#8-the-sources-bytes), unchanged.
