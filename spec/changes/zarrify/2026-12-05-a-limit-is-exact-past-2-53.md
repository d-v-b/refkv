Changed 2026-12-05: a limit the caller sets past 2^53 is held to exactly, and a budget message
states it exactly ([§1.10](../../zarrify.md#110-limits)): the format's checks compared it, and
printed it, as binary64, which rounds it (`2^62 + 1` was compared as `2^62`, and `2^62` printed as
`4611686018427388000`); a count a format checks against a limit past 2^53 is compared exactly too.
A limit and its message at the defaults, and every output of an input within its limits, are as
they were.
