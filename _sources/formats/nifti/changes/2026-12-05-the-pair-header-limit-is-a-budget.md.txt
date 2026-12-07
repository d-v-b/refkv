Changed 2026-12-05: the 2^24 bytes of a header-and-image pair's header file are the budget
`nifti.max_header`, which a caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)).
The message of a header file past it, `the header file "<key>" of <size> bytes is more than <n>,
which the profile reads whole`, gains the prefix `budget: ` and the suffix
` (limit "nifti.max_header")`, and the error names the limit, Python's `BudgetExceeded`
([§7.5](../spec.md#75-header-and-image-pairs)). No NIfTI input's output changes.
