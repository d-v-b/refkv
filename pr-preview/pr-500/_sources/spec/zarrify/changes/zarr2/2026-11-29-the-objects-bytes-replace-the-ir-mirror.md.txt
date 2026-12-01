Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/zarr2.md](../../../../design/source-models/zarr2.md)). Every object of the
store that is not empty and not a present chunk's, the documents the convention reads among them,
is referenced whole at `refkv_source/objects/<k>`; the keys of the empty objects are
`refkv_source`'s member `empty`, and its source metadata is `{"empty": E, "ignored": I}`, each
member only when it is not empty, with no `ir`, so the group `refkv_source` is written only when
it has one ([§5](../../../../formats/zarr2/spec.md#5-other-objects),
[conventions §8](../../../conventions.md#8-the-sources-bytes)). The escaping of the objects' keys
moved to [conventions §8](../../../conventions.md#8-the-sources-bytes), unchanged.
