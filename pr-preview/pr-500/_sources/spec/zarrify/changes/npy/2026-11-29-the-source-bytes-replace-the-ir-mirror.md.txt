Changed 2026-11-29: the file's IR mirror leaves `refkv_source`, which no longer declares the
convention; the hierarchy references the file's bytes whole at `refkv_source/file`, and the root's
`source` gives the file's size as `size` ([§5](../../../../formats/npy/spec.md#5-source-metadata),
[conventions §8](../../../conventions.md#8-the-sources-bytes)). A member's header that is not presented may give a field's `descr` as a sub-array type, `[descr, shape]`, as it always did, which [§5.1](../../../../formats/npy/spec.md#51-the-root) now says.
