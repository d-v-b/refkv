Changed 2026-12-05: four limits of refkv's budget have names (`records`, `elements`,
`descriptions`, `rows`), and a caller may set any of them in place of its default
([§1.10](../../zarrify.md#110-limits)). An input that passes one is rejected with a message naming
it, `budget: <what> (limit "<name>")`: the records and elements messages of
[§1.2](../../zarrify.md#12-input) gain the `(limit …)` part. None of the four changes the output of
an input within it.
