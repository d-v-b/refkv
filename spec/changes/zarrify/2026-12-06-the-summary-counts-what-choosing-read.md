Changed 2026-12-06, with no change to an unnamed input's output but for its summary's `planner`
counts: the reads choosing a file's profile made ([§1.2](../../zarrify.md#12-input)) count in its
`requests` and `bytes`, each a request, as the run's own reads do, and toward the planner's budget.
Since 2026-12-05 they had been left out, and a small file the chooser had read whole showed no bytes
read. The bytes that opened a remote source are still not counted, so a local file's counts hold
the chooser's first read where a remote file's do not. The browser binding's counts are unchanged.
