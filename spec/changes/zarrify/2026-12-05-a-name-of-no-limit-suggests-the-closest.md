Changed 2026-12-05: a name of no limit is refused with refkv's own limits and the rule a
profile's follow, and no longer with every limit's name ([§1.10](../../zarrify.md#110-limits)):
`no limit "x": refkv's limits are records, elements, …` is now `no limit "x": refkv's own limits
are records, elements, …, and a profile's are named after it, <profile>.<name>`; for a profile that
has no limits, `no profile "p" has limits; those that do are …` is now `no profile "p" has limits
(a profile's are named after it, <profile>.<name>)`. Each message, and those for a profile with no
limits and for a limit a profile does not name, ends with up to three of the limits closest to the
name, the profile's own first (`; did you mean "rows"?`). Python's `limits=` and `refkv zarrify
--limit` give the core's message (`refkv._core.check_limits`), and the command's usage names
refkv's own limits and the rule, not every profile's.
