Changed 2026-12-07: an attribute the profile reads whose records are more than 2^24 bytes refuses the
input, naming the budget `hdf4.attribute_bytes`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§9.3](../spec.md#93-checks)); raised,
the description holds its bytes and value. The parser had left them out of the description whatever
the caller's limits. refkv's convention still presents no attribute of more than 2^24 bytes, its
reason `budget` ([§7](../spec.md#7-attributes)), an output rule now of its own
(`presented_attribute_bytes`), so no output within the defaults changes but a file holding such an
attribute, which is refused.
