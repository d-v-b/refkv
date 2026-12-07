Changed 2026-12-07: refkv's own text of a value it read within `json_depth`, read back to present
it (a codec's configuration in a stored array's description, a safetensors store's configuration,
a node's `zarr.json` that a layout, a shard or the source metadata amends), is read as deep as the
value nests, as [§1.6](../../zarrify.md#16-json-documents) says; past 128 levels such a value had
been left out, written as null, or had refused the input as refkv's own error. No input of the
manifests nests that deep, so no output of them changes.
