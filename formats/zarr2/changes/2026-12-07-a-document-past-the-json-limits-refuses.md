Changed 2026-12-07: the `.zarray` or `.zattrs` of an array below the root past the caller's
`json_bytes` or `json_depth` (2^24 bytes and 256 unless the caller sets them) refuses the store as
past that budget, naming it, as any other document does ([§2](../spec.md#2-nodes),
[§3.4](../spec.md#34-arrays-that-are-not-presented)); such an array had been not presented, with
the reason, whatever the caller's limits. An empty document still leaves its array out.
