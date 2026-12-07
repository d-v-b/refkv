Changed 2026-12-07: the IR holds the value of every tag the profile reads (the table's, the
layout's and the pointer tags'), whatever its size, as its element's value
([source-model.md](../source-model.md#values)); QPTIFF's and NDPI's IRs too. A value past 64 KiB, or
past 16 MiB of such values in all, had been an element of the file's bytes without its value unless
the description read it. The source models' limits `max_decode` and `eager_decode` are gone; the
reads stay within refkv's own `bytes_read`. No output or description changes.
