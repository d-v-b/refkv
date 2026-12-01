Changed 2026-11-29: the file's IR mirror leaves `refkv_source`, which no longer declares the
convention; the hierarchy references the file's bytes whole at `refkv_source/file`, and the root's
`source` gives the file's size as `size`; the chunks the root leaves out are in the file's bytes
only ([§5](../../../../formats/nd2/spec.md#5-source-metadata),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
