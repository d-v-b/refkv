Changed 2026-12-07: a short last LZW strip is read for its tail within the budgets
`tiff.max_padding` and `tiff.max_tail_read` alone ([§4.5](../spec.md#45-strips),
[§7.6](../spec.md#76-the-description)). Past their defaults it refuses the input naming the budget
(`budget: the image at <offset> pads its last LZW strip with <n> zero bytes, more than 4194304
(limit "tiff.max_padding")`), and with the budget raised it is padded: an LZW tail of more zeros
than the codes of one table hold writes a Clear code where the table fills (code 4094), as
libtiff's encoder does, before any zeros left, so that the decoder never defines entry 4095, and
continues with a new table. Past 2^22 zero
bytes or 2^24 bytes read, such a strip had rejected the input whatever the caller's budgets. The
strips' reads together count towards `bytes_read` like any other read, in place of the file's size
past which strips had been left out of the reads and rejected (`the short last LZW strips would be
read for their tails <n> bytes, more than the file's <size>`). No fixture's output changes.
