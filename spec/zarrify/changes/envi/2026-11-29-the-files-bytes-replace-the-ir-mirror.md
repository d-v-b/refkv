Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/envi.md](../../../../design/source-models/envi.md)): the header file, and
the data file when no chunk references it whole, are referenced whole at
`refkv_source/objects/<k>` ([conventions §8](../../../conventions.md#8-the-sources-bytes)), so the
header file is a url source, source 1, of every output ([§8.5](../../../../formats/envi/spec.md#85-chunks)). Only
the root declares the convention ([§1](../../../../formats/envi/spec.md#1-declaration)).
