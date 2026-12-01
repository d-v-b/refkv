Changed 2026-11-29: the file's IR mirror leaves `refkv_source`, which no longer declares the
convention; the hierarchy references the file's bytes whole at `refkv_source/file`, a compressed
file's as they are, and the root's `source` gives the file's size as `size`
([§6](../../../../formats/fits/spec.md#6-the-sources-bytes),
[conventions §8](../../../conventions.md#8-the-sources-bytes)).
