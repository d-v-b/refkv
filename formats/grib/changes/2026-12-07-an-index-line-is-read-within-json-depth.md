Changed 2026-12-07: an ECMWF index's JSON line is read as deep as it nests within the caller's
`json_depth`, and one past it refuses the input naming the limit
([§8.2](../spec.md#82-finding-the-messages)); a line past 128 levels had made the index unused,
whatever the caller's limits. An index changes the reads and not the output but for the root's
`index`, which names such an index now. No input of the manifest has such a line, so no output of
it changes.
