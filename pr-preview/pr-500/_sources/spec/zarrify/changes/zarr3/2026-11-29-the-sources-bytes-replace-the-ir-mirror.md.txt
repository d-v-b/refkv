Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/zarr3.md](../../../../design/source-models/zarr3.md)). In the listed form,
every object that is not empty and not a present chunk's, the nodes' `zarr.json` among them, is
referenced whole at `refkv_source/objects/<k>`, and the keys of the empty objects are
`refkv_source`'s member `empty`; in the zipped form, `refkv_source/file` references the zip file
whole and the root's `source` gives its `size`. `refkv_source`'s source metadata is `empty` and
`ignored`, each only when it is not empty, with no `ir`, and the group is written only when it has
one ([§5](../../../../formats/zarr3/spec.md#5-other-objects), [§7.3](../../../../formats/zarr3/spec.md#73-chunks-and-other-objects),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
