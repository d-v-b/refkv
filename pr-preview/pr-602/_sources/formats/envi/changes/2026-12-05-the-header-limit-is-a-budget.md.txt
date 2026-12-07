Changed 2026-12-05: the 2^24 bytes of the header file are the budget `envi.max_header`, which a
caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). The message of a header
file past it, `the ENVI header file is <size> bytes, more than <n>`, gains the prefix `budget: ` and
the suffix ` (limit "envi.max_header")`, and the error names the limit, Python's `BudgetExceeded`
([§8.1](../spec.md#81-the-header-file)). No ENVI input's output changes.
