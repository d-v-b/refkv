Changed 2026-12-07: the 2^24 (16777216) bytes to which a Micro-Manager stack's summary is read are
the budget `tiff.max_summary` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§7.5](../spec.md#75-micro-manager-stacks)). A file whose header and index map's header are a
Micro-Manager stack's and whose summary is longer, within the file, refuses the input before the
summary is read (`budget: the Micro-Manager summary at 40 is <L> bytes, more than 16777216 (limit
"tiff.max_summary")`); with the budget raised it is read as a Micro-Manager stack when its summary
is a JSON object. Such a file had been read as a TIFF like any other whatever the caller's
limits. No fixture's output changes.
