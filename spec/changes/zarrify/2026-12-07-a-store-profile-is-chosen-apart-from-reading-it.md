Changed 2026-12-07: a store's profile is chosen before the store is read, and apart from that reading
([§1.4](../../zarrify.md#14-store-inputs)), as a file's is: by its root keys, then by OME-Zarr's
detector, the test of OME-NGFF 0.4, for a store they give to Zarr v2. The test reads within the
caller's limits, as the run does, whose reads it counts toward. A document that test cannot
parse no longer rejects an unnamed store: the store is then Zarr v2's, whose output rejects the
document, as before, if Zarr v2 reads it. A store whose unparsable document Zarr v2 does not read
(one inside an array, say) is read where it was rejected, and a parse alone, with no output, no
longer rejects one whose document Zarr v2 reads. A store named as `ome-zarr` is rejected as before
([§1.7](../../zarrify.md#17-named-inputs-and-layouts)). Every other store's output is unchanged
but for its summary's `batches`, one lower for a Zarr v2 store that is not OME-Zarr's when the
test read a document Zarr v2 does not read: that document is counted in `objects`, `requests` and
`bytes`, as before, but in no batch.
