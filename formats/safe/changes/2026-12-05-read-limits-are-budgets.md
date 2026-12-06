Changed 2026-12-05: the 2^24 bytes of the product and tile metadata and the 256 levels their
elements nest, a band file's 1024 boxes before its `jp2c` box and 65536 bytes of main header rest,
a chunk's 4096 bytes of tail, and, in the zip form, a deflated XML document's 2^26 bytes and the
deflated XML documents' 2^27 bytes together are the budgets `safe.max_xml`, `safe.max_xml_depth`,
`safe.max_boxes`, `safe.max_rest`, `safe.max_tail`, `safe.max_deflated` and `safe.max_inflated`,
which a caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§2.1](../spec.md#21-objects), [§8.3](../spec.md#83-band-files), [§8.4](../spec.md#84-the-zip-form),
[§8.5](../spec.md#85-rejection-and-limits), [§8.6](../spec.md#86-chunks)). An input past one is a
budget error naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise:
the messages `<document> is larger than 2^24 bytes`, `<document> is not well formed: elements nest
more than 256 deep at <offset>`, `a band file has no jp2c box in its first 1024 boxes`, `a band
file's main header is more than 65536 bytes`, `the empty tiles of a chunk of tile <t> would take
more than 4096 bytes`, `the deflated XML document <key> is larger than 2^26 bytes` and `the deflated
XML documents are larger than 2^27 bytes together` gain the prefix `budget: ` and the suffix
` (limit "<name>")`. With `safe.max_tail` raised, a chunk of more than 65535 tiles, or an empty tile
whose `Psot` would pass 2^32 − 1, is rejected, as the 4096-byte bound rejected it before. No SAFE
input's output changes.

Each budget's message states the limit in force, the caller's or else the default, in decimal:
`<document> is larger than 2^24 bytes` is `<document> is larger than <limit> bytes`, `the deflated
XML document <key> is larger than 2^26 bytes` is `the deflated XML document <key> is larger than
<limit> bytes`, and `the deflated XML documents are larger than 2^27 bytes together` is `the
deflated XML documents are larger than <limit> bytes together` (by default 16777216, 67108864 and
134217728).
