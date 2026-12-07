Changed 2026-12-07: whether a store is OME-Zarr's is decided before this profile reads it
([§7](../spec.md#7-zarr-v2-profile)), and the documents that test read are not read again. A store
whose document the test cannot parse is rejected unless its profile is named, as before, but before
it is read, its message ending `: the profile could not be chosen: name the input's profile`; named
as this profile's, it is read by this profile. The output of every store is unchanged but for its
summary's `batches`, one lower when the test read a document this profile does not read
(spec/zarrify.md's fragment of this date).
