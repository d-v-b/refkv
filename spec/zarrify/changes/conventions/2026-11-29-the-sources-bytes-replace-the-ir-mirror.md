Changed 2026-11-29: `refkv_source` holds the source's bytes, by reference, and no longer the
source's IR. [§8](../../../conventions.md#8-the-sources-bytes) is the rule in place of the IR
mirror: a file is referenced whole at `refkv_source/file`, and the root's `source` gives its
`size`; each object of a store (or of a file read as a store) that no other entry references whole
is referenced at `refkv_source/objects/<k>`, and the keys of the empty objects are
`refkv_source`'s member `empty`. The IR's table (`refkv_source/ir`), its view (`refkv_source/tree`)
and their declarations leave every output, and so do the mirror's budget and its rejection.
[§11.3](../../../conventions.md#113-the-sources-bytes) says what a format document gives in place
of its source model, which is internal now ([design/IR.md](../../../../design/IR.md)). Every
format's output changes with it (d-v-b/refkv#459, step 2d). A file that is an archive of entries (a Zarr v3 zip) records the names its listing ignores as `ignored`, as a zip's mirror did beside its description. An informative paragraph of [§8](../../../conventions.md#8-the-sources-bytes), **Checking the source**, says how a reader checks that a referenced source is still the one the archive was made from.
