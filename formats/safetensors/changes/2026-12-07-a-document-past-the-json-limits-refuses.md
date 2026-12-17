Changed 2026-12-07: a store's index or configuration past the caller's `json_bytes` or `json_depth`
(2^24 bytes and 256 unless the caller sets them) refuses the store as past that budget, naming it
([§9.3](../spec.md#93-reading-and-checks)); one past 2^24 bytes had been not read and recorded with a
`problem`, and one past 256 levels with a `problem` too, whatever the caller's limits.
