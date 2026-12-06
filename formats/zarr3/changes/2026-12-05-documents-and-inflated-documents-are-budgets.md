Changed 2026-12-05: each candidate's `zarr.json` is read within the caller's limits `json_bytes`
and `json_depth` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§3.3](../spec.md#33-nodes-that-are-not-presented)), which it read at their defaults whatever the
caller set; and the 2^27 bytes the zip form's deflated documents inflate to in all are the budget
`zarr3.max_inflated`, which a caller raises ([§7.4](../spec.md#74-the-zip-form)). A root whose
document is past `json_bytes` or `json_depth`, and a zip file past `zarr3.max_inflated`, is a budget
error naming the limit, Python's `BudgetExceeded`, in place of a rejection no caller could raise:
the messages `zarr.json: JSON document of S bytes exceeds 16777216`, `zarr.json: JSON document of S
compressed bytes exceeds 16777216`, `zarr.json: JSON nests more than 256 deep` and `the deflated
documents are larger than 2^27 bytes together` gain the prefix `budget: ` and the suffix
` (limit "<name>")`. A node below the root whose document is past 2^24 bytes or 256 levels is
still not presented, with the reason as before, whatever the caller's limits, and one within those
but past a lower limit the caller set is a budget error naming it. A document read within the limits is read again by the plan whatever refkv's text of it holds,
which may be longer than the document (a number written again): one whose text passes 2^24 bytes,
which was refused or not presented as longer than 16777216 bytes, now is presented
([spec/zarrify.md §1.6](../../../spec/zarrify.md#16-json-documents)); no other Zarr v3 input's output changes.
The message of `zarr3.max_inflated` states the limit in force, the caller's or else the default, in
decimal: `the deflated documents are larger than 2^27 bytes together` is `the deflated documents are
larger than <limit> bytes together` (by default 134217728).
