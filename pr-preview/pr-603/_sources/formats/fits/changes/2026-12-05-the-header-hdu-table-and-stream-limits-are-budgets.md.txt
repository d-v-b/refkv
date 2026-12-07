Changed 2026-12-05: the 2^24 bytes of a header, the 65536 HDUs, the 2^26 bytes of a tile-compressed
image's table and the 2^31 bytes of a compressed file are the budgets `fits.max_header`,
`fits.max_hdus`, `fits.max_table` and `fits.max_stream`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§9.3](../spec.md#93-checks)). The
messages of an input past one, `HDU <i>: no END card in the <n> bytes from <offset>` (where the
budget, not the file's end, ended the scan), `more than <n> HDUs`, `HDU <i>: a <n>-byte table is
more than <m> bytes` and `a <method> file of <size> bytes, over the <n> a reader would have to hold
to read any of it`, gain the prefix `budget: ` and the suffix ` (limit "<name>")`, and the error names
the limit, Python's `BudgetExceeded`. A header with no `END` card to the file's end is rejected as
before. An `END` card is looked for in the header's first `fits.max_header` bytes alone, whatever
more of the file a read held, which only a value below 65536 changes. `ZDITHER0`'s 1 to 10000 is the
tiled-image convention's, and stays a rejection. No FITS input's output changes.
