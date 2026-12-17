Changed 2026-12-07: a short last LZW strip is read for its tail within the budgets
`qptiff.max_padding` and `qptiff.max_tail_read` alone ([§4.2](../spec.md#42-tiles-and-strips)), as
the TIFF convention's are
([tiff changes](../../tiff/changes/2026-12-07-lzw-tails-are-read-within-their-budgets.md)): past
their defaults it refuses the input naming the budget, and with the budget raised it is padded,
where past 2^22 zero bytes or 2^24 bytes read it had rejected the input whatever the caller's
budgets. The strips' reads together count towards `bytes_read` in place of the file's size. No
fixture's output changes.
