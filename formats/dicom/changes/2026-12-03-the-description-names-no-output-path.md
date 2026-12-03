Changed 2026-12-03, with no change to any output: a `BulkDataURI` of the description is relative to
the file itself, `?offset=<o>&length=<n>`, and the projection puts `refkv_source/file` before it
([§7.8](../spec.md#78-the-description)). The bound on
a gathered sequence's `Structures` ([§5.2](../spec.md#52-the-datasets-as-json)) still counts each URI
with it.
