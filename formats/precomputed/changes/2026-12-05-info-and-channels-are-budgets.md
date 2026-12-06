Changed 2026-12-05: `info` is read within the caller's limits `json_bytes` and `json_depth`
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§11.2](../spec.md#112-rejection)),
which it read at their defaults whatever the caller set; and the 65535 channels a volume has at
most are the budget `precomputed.max_channels`, which a caller raises
([§2](../spec.md#2-the-info-document)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `info: JSON document
of S bytes exceeds 16777216`, `info: JSON nests more than 256 deep` and `info: num_channels N is
not 1 to 65535 channels` (for N above 65535) gain the prefix `budget: ` and the suffix
` (limit "<name>")`. A `num_channels` that is not an integer from 1 is rejected as before, and a description planned
under a lower `precomputed.max_channels` than its `num_channels` is refused with that budget's error
rather than read as one channel. No
precomputed input's output changes.
