Changed 2026-12-04, with no change to any output: the Zarr v3 profile, asked for its stored arrays
in full (by `refkv.build.read` or a plugin layout, never by `zarrify` alone), reads the index of
each shard of a sharded array, in a range, for the array's stored description
([§1.4](../../zarrify.md#14-store-inputs), **Reading an object**). The output does not depend on a
chunk's bytes.
