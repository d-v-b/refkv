Changed 2026-12-03, with no change to any output but the informative summary's `batches`: the store
run reads the edge chunks the projection copies after its parser is done, so the parser no longer
decides how the data is cut. A detached header's file that is read in one request at the end is in
the parser's last batch, and the copied chunks are in one after it, where both were in one, so
`batches` is one more when an input has both ([§8.1](../spec.md#81-the-header),
[§8.6](../spec.md#86-summary), [§8.7](../spec.md#87-the-description)).
