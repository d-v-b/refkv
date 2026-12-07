Changed 2026-12-05: a limit the caller sets, a format's too, is held to exactly past 2^53, and a
budget message states it exactly ([§1.10](../../zarrify.md#110-limits)): a count a format checks
against a limit is compared with the caller's value as it is, not rounded to binary64. A limit and
its message at the defaults, and every output of an input within its limits, are as they were.
