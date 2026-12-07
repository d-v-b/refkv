Changed 2026-12-07: a store's profile is chosen before the store is read, and apart from that reading
([§1.4](../../zarrify.md#14-store-inputs)), as a file's is: by its root keys, then by OME-Zarr's
detector, the test of OME-NGFF 0.4, for a store they give to Zarr v2. The test reads within the
caller's limits, as the run does, whose reads it counts toward. A document that test cannot
parse fails the choice: an unnamed store is rejected, as before, but before it is read, and the
message now ends `: the profile could not be chosen: name the input's profile`; a store named as
`zarr2` or `ome-zarr` is read as before ([§1.7](../../zarrify.md#17-named-inputs-and-layouts)).
A rejection by a store's run or by its output's checks now names the profile the store was read as
(`Rejected.format`): `ome-zarr` for a store chosen or named as OME-Zarr's, where it named `zarr2`. Every other store's output is unchanged
but for its summary's `batches`, one lower for a Zarr v2 store that is not OME-Zarr's when the
test read a document Zarr v2 does not read: that document is counted in `objects`, `requests` and
`bytes`, as before, but in no batch.
