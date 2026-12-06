Changed 2026-12-05: the store form holds its files' runs to the store's limits `requests` and
`bytes_read` in all, as a store run is, where it held each file's run to them alone
([§9.3](../spec.md#93-source-metadata), [spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)):
the requests and bytes of every file's run, a rejected file's and the request that opens a remote
file included, are counted together, and their default is a store run's for the store's objects. A store past one is refused naming it, with
a store run's message, `budget: more than N object reads (limit "requests")` or `budget: more than
N bytes read (limit "bytes_read")`, where a file's run past one gave `budget: more than N reads
(limit "requests")` or `budget: more than N read (limit "bytes_read")` with the file's own default.
No output of a store within its limits changes. A store whose files together make more than
`2^20 + 4 × o` requests (or read more than `2^24 + 2 × Z` bytes) is now refused at the defaults,
where each file's run was held to its own (`2^20 + Z_file / 64` requests); its caller raises
`requests`.
