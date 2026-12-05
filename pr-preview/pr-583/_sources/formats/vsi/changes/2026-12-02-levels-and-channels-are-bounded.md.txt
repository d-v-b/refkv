Changed 2026-12-02: an image has at most 64 levels and a `c` dimension at most 1024 channels
([§9.3](../spec.md#93-tiles-and-levels)); a tile of level 64 or more, or a `c` dimension of more
channels, rejects the input. One 32-bit field of a tile record, or of the ETS header, could declare
millions of either, each written to the output, which exhausted the memory of the zarrifier. Such
inputs were accepted where the memory was enough. No other input's output changes.
