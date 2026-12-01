Changed 2026-11-29: the file's IR mirror leaves `refkv_source`, which no longer declares the
convention; the hierarchy references the file's bytes whole at `refkv_source/file`, and the root's
`source` gives the file's size as `size` ([conventions §8](../../../conventions.md#8-the-sources-bytes)).
A `BulkDataURI`, and the root's `pixel_extra` and `trailing`, are
`refkv_source/file?offset=<o>&length=<n>`, the bytes' range in the file as dcm4che writes one, in
place of a path under `refkv_source`; `pixel_unreferenced` and `pixel_fragments` are `true`
([§5.1](../../../../formats/dicom/spec.md#51-the-root), [§5.2](../../../../formats/dicom/spec.md#52-the-datasets-as-json)). The members
the root leaves out are recoverable only from the file. In the store form, each file's hierarchy
under `instances/<j>` has its own `refkv_source/file` ([§9.3](../../../../formats/dicom/spec.md#93-source-metadata)). In the store form ([§9.3](../../../../formats/dicom/spec.md#93-source-metadata)), each other object of the store that is not empty, a rejected file among them, is referenced at the root's `refkv_source/objects/<k>`, and its empty objects' and ignored keys are the root `refkv_source`'s `empty` and `ignored`. A series whose UID has a segment `refkv_source` rejects the store. The store form holds to the limit of 2^24 objects every store has ([spec/zarrify.md §1.4](../../../zarrify.md#14-store-inputs)).
