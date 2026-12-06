Changed 2026-12-05: the 64 MiB of the `moov` box and of the `moof` boxes together is the budget
`mp4.max_moov`, and the 2^24 samples of a track the budget `mp4.max_samples`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). An input past one is a budget
error naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise: the
messages `the moof boxes are <n> bytes in all, more than 64 MiB`, `the <n>-byte moov box is larger
than 64 MiB` and `track <id> has <n> samples, more than 2^24` gain the prefix `budget: ` and the
suffix ` (limit "mp4.max_moov")` or ` (limit "mp4.max_samples")` ([§8.1](../spec.md#81-boxes)).
No MP4 input's output changes. A profile that runs this parser on bytes it holds (H5J's channels)
now meets these as budget errors, which refuse its file, where they were rejections.

Each of these messages states the limit in force, the caller's or else the default, in decimal:
`the moof boxes are <n> bytes in all, more than 64 MiB` is `the moof boxes are <n> bytes in all,
more than <limit> bytes`, `the <n>-byte moov box is larger than 64 MiB` is `the <n>-byte moov box is
larger than <limit> bytes`, and `track <id> has <n> samples, more than 2^24` is `track <id> has <n>
samples, more than <limit>` (by default 67108864, 67108864 and 16777216).
