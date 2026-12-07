Changed 2026-12-07, with no change to an output but for the browser binding's summary's `planner`
counts: what choosing a file's profile reads is read within the caller's limits `requests` and
`bytes_read` ([§1.2](../../zarrify.md#12-input), [§1.10](../../zarrify.md#110-limits)), and a read
past either refuses the file then, naming it, rather than once the chosen profile's run begins; the
run is given those bytes without reading them again, and counts them as its own, as the store
chooser's documents already were ([§1.4](../../zarrify.md#14-store-inputs)). The browser binding
now counts them too, in its summary's `planner` `requests` and `bytes`, as the Python and CLI
bindings have since 2026-12-06.
