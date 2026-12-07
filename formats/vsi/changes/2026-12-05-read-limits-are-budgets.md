Changed 2026-12-05: the 2^28-byte `.vsi` file, containers nested 64 deep, the 2^20 fields of a
container, the 65536 IFDs of the chain, the 2^24 tiles of a tile file, the 64 levels of an image and
the 1024 channels of a `c` dimension are the budgets `vsi.max_vsi`, `vsi.max_depth`,
`vsi.max_fields`, `vsi.max_ifds`, `vsi.max_tiles`, `vsi.max_levels` and `vsi.max_channels`, which a
caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§9.3](../spec.md#93-tiles-and-levels)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `the .vsi file of <n>
bytes is larger than 268435456`, `containers nested more than 64 deep at <offset>`, `the container
at <offset> declares <n> fields, more than 1048576`, `more than 65536 IFDs`, `<key>: <n> tiles` (of
a count above the limit), `<key>: tile <k> is of level <l>, so its image has more than 64 levels`
and `stack <id> has <n> channels, more than 1024` gain the prefix `budget: ` and the suffix
` (limit "<name>")`. A negative tile count is rejected as before. The `.vsi` file's size is checked
from the listing, before the file is read ([§9.1](../spec.md#91-the-vsi-file)). No VSI input's
output changes.
