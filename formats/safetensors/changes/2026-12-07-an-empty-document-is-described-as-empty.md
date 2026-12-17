Changed 2026-12-07: an empty index or configuration is described with the error "invalid JSON: an
empty document" ([§9.3](../spec.md#93-reading-and-checks)), as Zarr's stores describe one, where
it had been described as longer than 2^24 bytes. No input of the manifest has an empty document,
so no output of it changes.
