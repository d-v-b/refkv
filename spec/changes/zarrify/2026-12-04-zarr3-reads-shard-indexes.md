Changed 2026-12-04, with no change to any output's entries: the Zarr v3 profile reads the index of
each shard of a sharded array, in a range, for the array's stored description
([§1.4](../../zarrify.md#14-store-inputs), **Reading an object**). The output still does not
depend on a chunk's bytes.
