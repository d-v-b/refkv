Changed 2026-12-05: the 2^20 octets of a section 1 to 5 and the 4096 bytes of padding are the
budgets `grib.max_section` and `grib.max_padding`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§8.2](../spec.md#82-finding-the-messages),
[§8.4](../spec.md#84-checks-and-rejection)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `the section <n> of
the GRIB message at byte <at> has <length> octets, more than the profile reads` and `the bytes at
byte <at> are not a GRIB message` gain the prefix `budget: ` and the suffix ` (limit "<name>")`.
With `grib.max_padding` raised, padding past 4100 bytes is read on in windows, each twice the last.
Whether the file agrees with its index at a listed offset is decided at the default limits whatever
the caller's budgets, and a listed message within them past a caller's lower `grib.max_section`
refuses the input with its budget error. No GRIB input's output changes.
Each budget's message states the limit in force, the caller's or else the default, in decimal:
`the section <n> of the GRIB message at byte <at> has <length> octets, more than the profile reads`
is `the section <n> of the GRIB message at byte <at> has <length> octets, more than <limit>` (by
default 1048576), and `the bytes at byte <at> are not a GRIB message` is `the bytes at byte <at> are
not a GRIB message, nor padding of at most <limit> bytes` (by default 4096).
