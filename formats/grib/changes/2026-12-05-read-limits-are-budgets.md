Changed 2026-12-05: the 2^20 octets of a section 1 to 5 and the 4096 bytes of padding are the
budgets `grib.max_section` and `grib.max_padding`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§8.2](../spec.md#82-finding-the-messages),
[§8.4](../spec.md#84-checks-and-rejection)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `the section <n> of
the GRIB message at byte <at> has <length> octets, more than the profile reads` and `the bytes at
byte <at> are not a GRIB message` gain the prefix `budget: ` and the suffix ` (limit "<name>")`.
With `grib.max_padding` raised, padding past 4100 bytes is read on in windows, each twice the last. No GRIB input's output
changes.
