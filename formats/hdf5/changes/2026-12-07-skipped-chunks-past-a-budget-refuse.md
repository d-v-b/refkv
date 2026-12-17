Changed 2026-12-07: the chunks of a dataset that deflate skipped, which the profile reads for their
Adler-32s ([§3.2](../spec.md#32-chunks)), are read within the new budget `hdf5.max_skipped_bytes`,
2^26 bytes unless the caller sets it: past it the input is refused, naming it (`budget: the chunks
deflate skipped of a dataset are more than <n> bytes (limit "hdf5.max_skipped_bytes")`,
[§8.3](../spec.md#83-checks)), and with it raised they are read and the dataset is presented. Past
2^26 bytes their Adler-32s had not been read, whatever the caller's limits, and the dataset had not
been presented (`filter_mask`). No input within the default changes.
