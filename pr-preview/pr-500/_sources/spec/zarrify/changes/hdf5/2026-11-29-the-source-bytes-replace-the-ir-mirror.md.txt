Changed 2026-11-29: the file's IR mirror leaves `refkv_source` ([§7](../../../../formats/hdf5/spec.md#7-source-metadata),
[conventions §8](../../../conventions.md#8-the-sources-bytes)). A file input's bytes are
referenced whole at `refkv_source/file`, and the root's `source` gives the file's size as `size`;
a file read as a store ([§8.6](../../../../formats/hdf5/spec.md#86-external-files)) has each file it read that no
other entry references whole at `refkv_source/objects/<k>`, and the keys of the empty ones in the
member `empty` of `refkv_source`'s source metadata. `refkv_source` declares the convention only
then.
