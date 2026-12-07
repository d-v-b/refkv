Changed 2026-12-05: the 16 coordinates of a tile record, which the format does not bound (its ETS
header lists at most 10 sizes, and a coordinate past them has the size 1), are the budget
`vsi.max_coordinates`, which a caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§9.2](../spec.md#92-the-tile-files), [§9.3](../spec.md#93-tiles-and-levels)). A tile file of more is
a budget error naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise:
`<key>: <n> coordinates per tile` (of a count above 16) is `budget: <key>: <n> coordinates per
tile, more than <limit> (limit "vsi.max_coordinates")`, the limit in force, the caller's or else
16. A tile file of fewer than 2 is rejected as before. The source metadata's `ets.coordinates` has
no maximum in [schema.json](../schema.json), so that an output read with the budget raised is
valid. Each other budget's message states the limit in force too: `<key>: <n> tiles` (of a count
above the limit) is `<key>: <n> tiles, more than <limit>` (by default 16777216). No VSI input's
output changes.
