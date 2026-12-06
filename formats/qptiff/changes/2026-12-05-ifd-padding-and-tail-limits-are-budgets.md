Changed 2026-12-05: in a QPTIFF file, the 100000 IFDs read, the 2^22 zero bytes a short last strip
is padded with and the 2^24 bytes of a short last LZW strip read for its tail are the budgets
`qptiff.max_ifds`, `qptiff.max_padding` and `qptiff.max_tail_read`
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). An input past one is a budget error
naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise: the messages
`too many IFDs`, `level <l> pads its last strip with <n> zero bytes, more than 4194304` and `level
<l>'s last LZW strip would be read up to <n> bytes for its tail, more than 16777216` gain the prefix
`budget: ` and the suffix ` (limit "qptiff.max_ifds")`, ` (limit "qptiff.max_padding")` or
` (limit "qptiff.max_tail_read")` ([§4.2](../spec.md#42-tiles-and-strips),
[§7](../spec.md#7-qptiff-profile)), each stating the limit in force, the caller's or else the
default, in decimal (`too many IFDs` is `more than <limit> IFDs`, by default 100000). A short last
LZW strip's tail is still read within 2^22 zero bytes and 2^24 bytes whatever the budgets are, as
in a TIFF file: a strip past either keeps its rejection without a budget's prefix, and a strip
within them past the caller's lower `qptiff.max_padding` or `qptiff.max_tail_read` refuses the
input when the file is parsed, as `budget: the image at <offset> pads its last LZW strip with <n>
zero bytes, more than <limit>` or `budget: the image at <offset>'s last LZW strip would be read up
to <n> bytes for its tail, more than <limit>`, with the limit's suffix. No QPTIFF input's output
changes, nor its description.
