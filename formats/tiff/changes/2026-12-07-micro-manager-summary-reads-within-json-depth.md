Changed 2026-12-07: a Micro-Manager stack's summary is read as deep as it nests within the caller's
`json_depth` (256 levels by default), and one nested deeper refuses the input with a budget error
naming it (`budget: JSON nests more than 256 deep (limit "json_depth")`)
([§7.5](../spec.md#75-micro-manager-stacks),
[spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). A summary nested more than 128 levels
deep had been read as no summary, whatever the caller's limits, and its file as a TIFF like any
other; one of 129 to 256 levels is now a Micro-Manager stack at the defaults. The summary is copied,
written and dropped a level at a time. No fixture's output changes.
