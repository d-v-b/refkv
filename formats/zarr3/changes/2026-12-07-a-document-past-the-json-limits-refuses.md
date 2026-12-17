Changed 2026-12-07: the `zarr.json` of a node below the root past the caller's `json_bytes` or
`json_depth` (2^24 bytes and 256 unless the caller sets them) refuses the store as past that budget,
naming it, as the root's does ([§3.3](../spec.md#33-nodes-that-are-not-presented)); such a node had
been not presented, with the reason, whatever the caller's limits. An empty document still leaves
its node out.
