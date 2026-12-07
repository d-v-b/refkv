Changed 2026-12-05: the 1024 channels are the budget `h5j.max_channels`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§8.3](../spec.md#83-checks)): its
message, `budget: more than <n> channels`, gains the suffix ` (limit "h5j.max_channels")`, and the
error names the limit, Python's `BudgetExceeded`. A channel's MP4 file past a budget of the MP4
profile (`mp4.max_moov`, `mp4.max_samples`) now refuses the H5J file with that budget's error, where
the channel was left unread with the rejection as its reason ([§8.2](../spec.md#82-channels)). No
H5J input's output changes.
