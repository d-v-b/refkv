Changed 2026-11-29: the IR mirror leaves `refkv_source`, with the source model
([design/source-models/grib.md](../../../../design/source-models/grib.md)): the GRIB file, when no
chunk references it whole, and every index file found that is not empty are referenced whole at
`refkv_source/objects/<k>`, so an index file is a url source of the output
([§8.5](../../../../formats/grib/spec.md#85-chunks)); an empty index file is named in `refkv_source`'s member `empty`
([§8.2](../../../../formats/grib/spec.md#82-finding-the-messages),
[conventions §8](../../../conventions.md#8-the-sources-bytes)). `refkv_source` declares the
convention only when it has that member ([§1](../../../../formats/grib/spec.md#1-declaration)).
