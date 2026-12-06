Changed 2026-12-05: the profile's budgets are named, and a caller raises each
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§8.3](../spec.md#83-checks)): the
131072 objects `hdf5.max_objects`, the 64 links deep `hdf5.walk_depth`, the 2^26 bytes of a dataset
of strings or references `hdf5.max_storage_bytes`, the 2^20 strings `hdf5.max_strings`, and the
4096 rounds of dependent reads, a rejection no caller could raise, now the budget
`hdf5.max_rounds`. Their messages, `budget: more than <n> objects`, `budget: objects more than <n>
links deep`, `budget: a dataset of strings or references of more than <n> bytes` and `budget: more
than <n> strings`, gain the suffix ` (limit "hdf5.<key>")`, and `more than <n> rounds of dependent
reads` the prefix `budget: ` and the suffix ` (limit "hdf5.max_rounds")`; the error names the limit,
Python's `BudgetExceeded`. The elements of a dataset past 2^26 bytes or the first 2^20 strings are
still not read whatever the caller's values ([§8.3](../spec.md#83-checks)), and the dataset is
described as not read, rejected only where the hierarchy presents it; its reason, `budget: a dataset
of strings or references of more than 67108864 bytes` or `budget: more than 1048576 strings`, loses
the prefix `budget: ` in the description and in the rejection, as it names no limit a caller
raises past them. A dataset within those but past a lower value the caller set refuses the input.
The chunks deflate skipped are still read for their Adler-32s within 2^26 bytes a dataset, whatever
the caller's values. A file an external link names that passes 4096 rounds of dependent reads now
refuses the store, naming `hdf5.max_rounds`, as a budget its reading passes does, where its link was
left recorded; of a file that reads within the caller's limits, one whose hierarchy is not presented
within the default limits still leaves its link recorded whatever the caller's limits, and one past
a lower limit the caller set refuses the input ([§8.6](../spec.md#86-external-files)). No other HDF5 output changes.
