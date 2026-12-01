Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/nrrd.md](../../../../design/source-models/nrrd.md)): the header file, and a
detached header's data file when its one chunk does not reference it whole, are referenced whole
at `refkv_source/objects/<k>` ([conventions §8](../../../conventions.md#8-the-sources-bytes)). A
detached header's file is then a url source, source 1, and the zero data source of a padded
detached input source 2 ([§8.5](../../../../formats/nrrd/spec.md#85-chunks)). Only the root declares the convention
([§1](../../../../formats/nrrd/spec.md#1-declaration)).
