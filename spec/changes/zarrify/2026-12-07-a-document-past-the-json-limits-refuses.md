Changed 2026-12-07: a store's document past `json_bytes` or `json_depth`, a node's below the root
too, refuses the input naming the limit ([§1.6](../../zarrify.md#16-json-documents),
[§1.10](../../zarrify.md#110-limits)); such a document had been left out past 2^24 bytes or 256
levels whatever the caller's limits, so that raising them read it no further.
