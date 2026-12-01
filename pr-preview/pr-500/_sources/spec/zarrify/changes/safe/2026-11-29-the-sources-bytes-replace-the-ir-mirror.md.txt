Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/safe.md](../../../../design/source-models/safe.md)). In the directory
form, every object that is not empty, the band files, the XML documents and the folder markers
among them, is referenced whole at `refkv_source/objects/<k>`, and the keys of the empty objects
are `refkv_source`'s member `empty`; in the zip form, `refkv_source/file` references the zip file
whole and the root's `source` gives its `size`. `refkv_source`'s source metadata is `empty_dirs`,
`empty` and `ignored`, each only when it is not empty, with no `ir`, and the group is written only
when it has one ([§6.3](../../../../formats/safe/spec.md#63-the-source-metadata-node),
[§6.4](../../../../formats/safe/spec.md#64-reconstruction), [§8.7](../../../../formats/safe/spec.md#87-other-objects),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
