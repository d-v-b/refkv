Changed 2026-12-05: the profile's bounds of what it reads are budgets, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)): the 65536 descriptor blocks
`hdf4.max_blocks`, the 2^20 descriptors `hdf4.max_descriptors`, the 2^20 bytes of a header element
`hdf4.header_bytes`, the 2^20 blocks of a linked element `hdf4.max_linked_blocks`, the 2^20 chunks
and 2^26 bytes of a chunk table `hdf4.max_chunks` and `hdf4.chunk_table_bytes`, and the 4096 rounds
of dependent reads `hdf4.max_rounds` ([§9.3](../spec.md#93-checks)). An input past one is a budget
error naming it, Python's `BudgetExceeded`: the messages `budget: more than <n> descriptor blocks`,
`budget: more than <n> descriptors`, `budget: tag <t> ref <r> is <n> bytes, more than <n> of a
header`, `budget: tag <t> ref <r> needs more than <n> linked blocks`, `budget: the chunk table ref
<c> of tag <t> ref <r> has more than <n> chunks` and `budget: the chunk table ref <c> of tag <t> ref
<r> is more than <n> bytes` gain the suffix ` (limit "hdf4.<key>")`, and `more than <n> rounds of
dependent reads`, a rejection no caller could raise, gains the prefix `budget: ` and the suffix
` (limit "hdf4.max_rounds")`. No HDF4 input's output changes.
A linked element whose blocks after the first are of 0 bytes, and whose length the first does not
hold, is rejected as blocks that hold less than its length (`the blocks of tag <t> ref <r> hold <n>
of its <length> bytes`), after the checks of its first block, where it passed the budget of linked
blocks whatever its value.
