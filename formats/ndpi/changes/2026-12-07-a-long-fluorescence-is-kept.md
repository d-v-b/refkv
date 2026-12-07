Changed 2026-12-07: level 0's Fluorescence tag is kept in the root's source metadata whatever its
length ([§2](../spec.md#2-the-source), [§5](../spec.md#5-source-metadata)), its bytes counting
towards the run's `bytes_read` like any other read, where one of more than 1024 bytes had been left
out as if absent. The one channel's label is still the Fluorescence only when it is at most 256
bytes, and `C0` otherwise. No fixture's output changes.
