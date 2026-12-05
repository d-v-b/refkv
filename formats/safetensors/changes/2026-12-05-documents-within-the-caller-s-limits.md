Changed 2026-12-05, with no change to any output at refkv's own limits: the store form reads each
index and configuration within the caller's `json_bytes` and `json_depth`
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§9.3](../spec.md#93-reading-and-checks)),
which it read at their defaults whatever the caller set.
