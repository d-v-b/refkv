Changed 2026-12-05: a node's `.zarray`, `.zgroup` and `.zattrs` are read within the caller's limits
`json_bytes` and `json_depth` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§2](../spec.md#2-nodes)), which were read at their defaults whatever the caller set. Where a
document past one rejects the input (the root's, a group's, or one a refinement's test reads), it
is a budget error naming the limit, Python's `BudgetExceeded`, in place of a rejection no caller
could raise: the messages `<key>: JSON document of S bytes exceeds 16777216` and `<key>: JSON nests
more than 256 deep` become `budget: <key>: JSON document of S bytes exceeds 16777216 (limit
"json_bytes")` and `budget: <key>: JSON nests more than 256 deep (limit "json_depth")`. An array
below the root whose document is past 2^24 bytes or 256 levels is still not presented, with the
reason as before, whatever the caller's limits ([§3.4](../spec.md#34-arrays-that-are-not-presented)),
and one within those but past a lower limit the caller set is a budget error naming it. A document read within the limits is read again by the plan whatever refkv's text of it holds,
which may be longer than the document (a number written again): one whose text passes 2^24 bytes,
which was refused or not presented as longer than 16777216 bytes, now is presented
([spec/zarrify.md §1.6](../../../spec/zarrify.md#16-json-documents)); no other Zarr v2
input's output changes.
