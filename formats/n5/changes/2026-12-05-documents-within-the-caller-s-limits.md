Changed 2026-12-05: each `attributes.json` is read within the caller's limits `json_bytes` and
`json_depth` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§2](../spec.md#2-nodes)),
which it read at their defaults whatever the caller set. A document past one is a budget error
naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise: the messages
`<key>: JSON document of S bytes exceeds 16777216` and `<key>: JSON nests more than 256 deep`
become `budget: <key>: JSON document of S bytes exceeds 16777216 (limit "json_bytes")` and
`budget: <key>: JSON nests more than 256 deep (limit "json_depth")`. No N5 input's output changes.
