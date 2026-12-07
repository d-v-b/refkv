Changed 2026-12-07: whether a store is OME-Zarr's is decided before this profile reads it
([§7](../spec.md#7-zarr-v2-profile)), and the documents that test read are not read again. A store
whose document the test cannot parse is this profile's: its output rejects the document if this
profile reads it, and reads the store where it was rejected if not (a document inside an array,
say). The output of every other store is unchanged but for its summary's `batches`, one lower when
the test read a document this profile does not read (spec/zarrify.md's fragment of this date).
