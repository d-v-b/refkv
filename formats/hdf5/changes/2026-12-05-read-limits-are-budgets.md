Changed 2026-12-05: the profile's budgets are named, and a caller raises each
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§8.3](../spec.md#83-checks)): the
131072 objects `hdf5.max_objects`, the 64 links deep `hdf5.walk_depth`, the 2^26 bytes of a dataset
of strings or references `hdf5.max_storage_bytes`, the 2^20 strings `hdf5.max_strings`, and the
4096 rounds of dependent reads, a rejection no caller could raise, now the budget
`hdf5.max_rounds`. Their messages, `budget: more than <n> objects`, `budget: objects more than <n>
links deep`, `budget: a dataset of strings or references of more than <n> bytes` and `budget: more
than <n> strings`, gain the suffix ` (limit "hdf5.<key>")`, and `more than <n> rounds of dependent
reads` the prefix `budget: ` and the suffix ` (limit "hdf5.max_rounds")`; the error names the limit,
Python's `BudgetExceeded`. A presented dataset whose elements were not read, past
`hdf5.max_storage_bytes` or `hdf5.max_strings`, is such a budget error, where it was a rejection
with the budget's words. No HDF5 input's output changes.
