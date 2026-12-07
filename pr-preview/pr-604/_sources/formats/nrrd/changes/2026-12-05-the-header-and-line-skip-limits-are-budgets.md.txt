Changed 2026-12-05: the 2^24 bytes of the header and the 2^24 bytes line skip scans are the budgets
`nrrd.max_header` and `nrrd.max_skip`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). The messages of an input past one,
`no blank line ends the NRRD header within its first <n> bytes` and `line skip <L>: its lines are
more than <n> bytes of <file>`, gain the prefix `budget: ` and the suffix ` (limit "<name>")`, and
the error names the limit, Python's `BudgetExceeded` ([§8.1](../spec.md#81-the-header),
[§8.4](../spec.md#84-the-data)). A header that a read holds whole, its first read's 65536 bytes
among them, is held to `nrrd.max_header` too, which only a value below 65536 changes. No NRRD
input's output changes.
