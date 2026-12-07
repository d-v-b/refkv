Changed 2026-12-05: every limit of refkv's budget that a valid input can pass has a name a caller
sets ([§1.10](../../zarrify.md#110-limits)): refkv's own gain `objects`, `references`, `repeats`,
`manifest`, `arrays`, `files`, `requests`, `bytes_read`, `json_bytes` and `json_depth`, and a
format's are named `<profile>.<name>`, each declared by its profile's source model and listed in its
format's document. [§1.10](../../zarrify.md#110-limits) says what is a limit (a bound a valid input can pass) and what is not (a
bound the format's own specification sets, a plain rejection). A refusal past one of these limits
is a budget error naming it, `budget: <what> (limit "<name>")`, where it was a rejection that named
no limit: the messages of [§1.4](../../zarrify.md#14-store-inputs) (`budget: more than 16777216
objects`), [§1.2](../../zarrify.md#12-input) (`budget: more than N refs`, `budget: more than
1048576 repeats`) and [§1.9](../../zarrify.md#19-sources-beside-the-input) (`budget: the input names
more than 65536 files`, `budget: documents name documents more than 16 levels deep`) gain the
`(limit …)` part, and [§1.6](../../zarrify.md#16-json-documents)'s document size and depth are the
limits `json_bytes` and `json_depth`. A bound a format reads around (marking a part of the
description unread, or leaving a node out, in place of refusing the source, as an HDF5 dataset
whose storage or strings pass theirs) stays the fixed bound it was whatever the caller's limits,
and a part within it past a caller's lower limit refuses the source with that limit's budget error.
No output of an input within its limits changes.
