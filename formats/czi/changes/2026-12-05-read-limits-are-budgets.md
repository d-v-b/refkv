Changed 2026-12-05: the 2^21 entries of the subblock directory, the 2^16 entries of the attachment
directory, the 2^16 series with an image and the 64 levels of an image are the budgets
`czi.max_entries`, `czi.max_attachments`, `czi.max_images` and `czi.max_levels`, which a caller
raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§7.3](../spec.md#73-rejection)),
and a file naming parts above 2^16 is past refkv's own budget `files`
([§7.9](../spec.md#79-several-files)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `the directory's
EntryCount <n> is not from 0 to 2097152` and `the attachment directory's EntryCount <n> is not from 0
to 65536` (of a count above the limit), `an image of <n> levels, more than 64` and `<n> series with an
image, more than 65536` gain the prefix `budget: ` and the suffix ` (limit "<name>")`, and `budget:
the input names more than 65536 files` the suffix ` (limit "files")`. A negative EntryCount is
rejected as before. No CZI input's output changes.
