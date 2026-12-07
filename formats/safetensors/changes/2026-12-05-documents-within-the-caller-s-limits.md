Changed 2026-12-05, with no change to any output at refkv's own limits: the store form refuses an
index or configuration within 16 MiB and 256 levels but past a lower `json_bytes` or `json_depth`
the caller set, naming the limit ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§9.3](../spec.md#93-reading-and-checks)); one past 16 MiB or 256 levels still has a `problem`, as
before, whatever the caller's limits.
