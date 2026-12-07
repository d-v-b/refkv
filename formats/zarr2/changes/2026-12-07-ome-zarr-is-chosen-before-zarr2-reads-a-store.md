Changed 2026-12-07: whether a store is OME-Zarr's is decided before this profile reads it
([§7](../spec.md#7-zarr-v2-profile)), and the documents that test read are not read again. A store
whose document the test cannot parse, and that this profile does not read (one inside an array), is
now read by this profile, where it was rejected. The output of every other store is unchanged but
for its summary's `batches` (spec/zarrify.md's fragment of this date).
