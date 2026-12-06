Changed 2026-12-05: in a QPTIFF file, the 100000 IFDs read, the 2^22 zero bytes a short last strip
is padded with and the 2^24 bytes of a short last LZW strip read for its tail are the budgets
`qptiff.max_ifds`, `qptiff.max_padding` and `qptiff.max_tail_read`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). An input past one is a budget error
naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise: the messages
`too many IFDs`, `level <l> pads its last strip with <n> zero bytes, more than 4194304` and `level
<l>'s last LZW strip would be read up to <n> bytes for its tail, more than 16777216` gain the prefix
`budget: ` and the suffix ` (limit "qptiff.max_ifds")`, ` (limit "qptiff.max_padding")` or
` (limit "qptiff.max_tail_read")` ([§4.2](../spec.md#42-tiles-and-strips),
[§7](../spec.md#7-qptiff-profile)). No QPTIFF input's output changes.

The message of `qptiff.max_ifds` states the limit in force, the caller's or else the default, in
decimal: `too many IFDs` is `more than <limit> IFDs` (by default 100000), as the other budgets'
messages state theirs.
