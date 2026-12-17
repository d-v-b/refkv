Changed 2026-12-07: an index file longer than the budget `grib.max_index` (2^24 bytes) refuses the
input, naming it (`budget: <key>: an index of <length> bytes is longer than 16777216 (limit
"grib.max_index")`), where it had been left unread; a 3.40 grid of more parallels than the budget
`grib.max_parallels` (8192) refuses it (`budget: a Gaussian grid of <N> parallels between a pole
and the equator, more than 8192 (limit "grib.max_parallels")`), where its fields had not been
presented (`gaussian`), once its other checks, but whether its `La1` is a row, would present it and
nothing else of the field rejects the input; with either raised the input reads on ([§2.4](../spec.md#24-grids),
[§8.2](../spec.md#82-finding-the-messages), [§8.4](../spec.md#84-checks-and-rejection)). A listed
offset is checked within the caller's limits, where it had been checked within the defaults, so a
caller's raised `grib.max_section` no longer sets the index aside; one past a budget sets it
aside, as any other offset the checks do not accept does.
