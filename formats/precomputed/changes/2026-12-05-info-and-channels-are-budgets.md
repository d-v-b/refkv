Changed 2026-12-05: `info` is read within the caller's limits `json_bytes` and `json_depth`
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§11.2](../spec.md#112-rejection)),
which it read at their defaults whatever the caller set; and the 65535 channels a volume has at
most are the budget `precomputed.max_channels`, which a caller raises
([§2](../spec.md#2-the-info-document)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `info: JSON document
of S bytes exceeds 16777216`, `info: JSON nests more than 256 deep` and `info: num_channels N is
not 1 to 65535 channels` (for N above 65535) gain the prefix `budget: ` and the suffix
` (limit "<name>")`. A `num_channels` that is not an integer from 1 is rejected as before. `info` read within the limits
is read again by the plan whatever refkv's text of it holds, which may be longer than the document
(a number written again): one whose text passes 2^24 bytes, which failed, now is presented
([spec/zarrify.md §1.6](../../../spec/zarrify.md#16-json-documents)); no other precomputed input's
output changes.
