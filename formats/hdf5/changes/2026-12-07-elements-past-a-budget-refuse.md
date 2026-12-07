Changed 2026-12-07: a dataset of strings, references or records of more than `hdf5.max_storage_bytes`
(2^26 bytes), or of strings past `hdf5.max_strings` (2^20 strings), now refuses the input, naming the
budget (`budget: a dataset of strings or references of more than <n> bytes (limit
"hdf5.max_storage_bytes")`, `budget: more than <n> strings (limit "hdf5.max_strings")`), and with the
budget raised its elements are read where one buffer of the platform holds them, and otherwise
rejected (`a dataset of strings or references of <n> bytes, more than one buffer holds`, on a 32-bit
platform) ([§8.3](../spec.md#83-checks)). Past the defaults the dataset had
been described as not read whatever the caller's values (`unread`: `a dataset of strings or
references of more than 67108864 bytes`, `more than 1048576 strings`), rejected only where the
hierarchy presented it. A file an external link names whose reading or hierarchy passes a limit of
the caller's now refuses the store, naming it, and with the limit raised the link is followed
([§8.6](../spec.md#86-external-files)); one whose hierarchy passed only the default limits had left
its link recorded whatever the caller's. An input past the defaults now refuses; no input within
them changes.
