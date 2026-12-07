Changed 2026-12-07: the 2^20 memory blocks the walk reads are the budget `lif.max_blocks`
([§7.2](../spec.md#72-reading), [§7.3](../spec.md#73-rejection)): a file with a readable block past
them refuses the input (`budget: more than 1048576 blocks, the block at <offset> past them (limit
"lif.max_blocks")`), where the walk had ended there, leaving the blocks after it in the tail; with
the budget raised they are walked. A LOF's one memory block counts towards it too: below 1 the LOF
refuses the input. An image whose rows in the IR's chunk map would pass what remains
of refkv's `rows` budget ([spec/stored-array.md §6](../../../spec/stored-array.md#6-in-the-ir))
refuses the input naming it (`budget: more than <n> chunk map entries (limit "rows")`), where its
stored array had been described without a grid against a bound of its own, `2^22 + 4 ×` the file's
size, whatever the caller's limit. No fixture's output changes.
