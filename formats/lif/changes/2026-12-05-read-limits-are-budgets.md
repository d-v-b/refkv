Changed 2026-12-05: the 2^27 bytes of the XML header and of a LOF's XML, the 16 dimensions and 1024
channels of an image, the 65536 fields of an image and series of the input, and a LAS X project's
2^27 bytes of a document, 2^28 bytes of documents and 16 levels of documents are the budgets
`lif.max_xml`, `lif.max_dimensions`, `lif.max_channels`, `lif.max_series`, `lif.max_document`,
`lif.max_documents` and `lif.max_depth`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§7.3](../spec.md#73-rejection),
[§8.3](../spec.md#83-limits)); an image's planes past the references a run makes are refkv's own
budget `references`. An input past one is a budget error naming it, Python's `BudgetExceeded`, in
place of a rejection no caller could raise: the messages `the XML header of <c> characters is longer
than 2^27 bytes`, `the LOF's XML of <c> characters is longer than 2^27 bytes`, `image <k> (<name>)
has <n> DimensionDescription elements, not 1 to 16` (more than 16), `image <k> (<name>) has <n>
ChannelDescription elements, not 1 to 1024` (more than 1024), `image <k> (<name>) has <F> fields,
more than 65536`, `the file has more than 65536 series`, `the document "<key>" of <n> bytes is
longer than 2^27 bytes` and `image <k> (<name>) has <n> planes, more than the <r> references the
file may have` gain the prefix `budget: ` and the suffix ` (limit "<name>")`, and `budget: documents
name documents more than 16 levels deep` and `budget: the documents are more than 2^28 bytes` gain
the suffix. An image of no dimensions or no channels is rejected as before. No LIF input's output
changes.
Each budget's message states the limit in force, the caller's or else the default, in decimal:
`the XML header of <c> characters is longer than 2^27 bytes` is `the XML header of <c> characters is
longer than <limit> bytes`, `the LOF's XML of <c> characters is longer than 2^27 bytes` is `the
LOF's XML of <c> characters is longer than <limit> bytes`, `the document "<key>" of <n> bytes is
longer than 2^27 bytes` is `the document "<key>" of <n> bytes is longer than <limit> bytes`, and
`the documents are more than 2^28 bytes` is `the documents are more than <limit> bytes` (by default
134217728, 134217728, 134217728 and 268435456), and the planes and references of `image <k> (<name>)
has <n> planes, more than the <r> references the file may have` are exact whole numbers, past 10^18
too.
