Changed 2026-12-05: the 100000 IFDs read, the 100000 planes of an OME-XML or ImageJ description,
the 2^22 zero bytes a short last strip is padded with and the 2^24 bytes of a short last LZW strip
read for its tail are the budgets `tiff.max_ifds`, `tiff.max_planes`, `tiff.max_padding` and
`tiff.max_tail_read` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). An input past
one is a budget error naming it, Python's `BudgetExceeded`, in place of a rejection no caller could
raise: the messages `too many IFDs`, `<n> planes is more than 100000`, `level <l> pads its last
strip with <n> zero bytes, more than 4194304` and `level <l>'s last LZW strip would be read up to
<n> bytes for its tail, more than 16777216` gain the prefix `budget: ` and the suffix ` (limit
"tiff.max_ifds")`, ` (limit "tiff.max_planes")`, ` (limit "tiff.max_padding")` or ` (limit
"tiff.max_tail_read")` ([§4.1](../spec.md#41-planes), [§4.5](../spec.md#45-strips),
[§7.1](../spec.md#71-reading)), each stating the limit in force, the caller's or else the default,
in decimal (`too many IFDs` is `more than <limit> IFDs`, by default 100000). A short last LZW strip's
tail is still read within 2^22 zero bytes and 2^24 bytes whatever the budgets are: a strip past
either keeps its rejection, `level <l> pads its last strip with <n> zero bytes, more than 4194304`
or `level <l>'s last LZW strip would be read up to <n> bytes for its tail, more than 16777216`,
without a budget's prefix, and a strip within them past the caller's lower `tiff.max_padding` or
`tiff.max_tail_read` refuses the input when the file is parsed, as `budget: the image at <offset>
pads its last LZW strip with <n> zero bytes, more than <limit>` or `budget: the image at <offset>'s
last LZW strip would be read up to <n> bytes for its tail, more than <limit>`, with the limit's
suffix ([§7.6](../spec.md#76-the-description)). No TIFF input's output changes, nor its description.
