Changed 2026-12-05: a name of no limit is refused with refkv's own limits and the rule a
profile's follow ([§1.10](../../zarrify.md#110-limits)): `no limit "x": refkv's limits are records,
elements, descriptions, rows` is now `no limit "x": refkv's own limits are records, elements, …,
and a profile's are named after it, <profile>.<name>`, naming every limit of refkv's own; a name
with a profile's before it is refused by that profile, as `no limit "<p>.<x>": no profile "<p>" has
limits (a profile's are named after it, <profile>.<name>)`, `no limit "<p>.<x>": the profile <p>
has none` or `no limit "<p>.<x>": the profile <p>'s limits are <its limits>`. Each message ends
with up to three of the limits closest to the name, the profile's own first (`; did you mean
"rows"?`). Python's `limits=` and `refkv zarrify --limit` give the core's message
(`refkv._core.check_limits`), and the command's usage names refkv's own limits and the rule a
profile's follow.
