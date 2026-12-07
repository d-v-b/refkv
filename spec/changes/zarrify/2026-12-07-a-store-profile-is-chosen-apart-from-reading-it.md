Changed 2026-12-07: a store's profile is chosen before the store is read, and apart from that reading
([§1.4](../../zarrify.md#14-store-inputs)), as a file's is: by its root keys, then by OME-Zarr's
detector, the test of OME-NGFF 0.4, for a store they give to Zarr v2. A document that test cannot
parse no longer rejects an unnamed store: the store is then Zarr v2's, which rejects the document
if it reads it, so only a store whose unparsable document lies inside an array is read where it
was rejected. A store named as `ome-zarr` is rejected as before
([§1.7](../../zarrify.md#17-named-inputs-and-layouts)). The output of every other store is
unchanged but for its summary's `batches`, which no longer counts a round of documents that the test
read outside the Zarr v2 profile's round: those reads are made before the store's run.
