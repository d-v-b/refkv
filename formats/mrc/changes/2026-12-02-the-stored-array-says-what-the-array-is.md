Changed 2026-12-02, with no change to any output of this convention: the parser's description no
longer has `data` or `gzip.skip`, nor its `elements` `data` (a gzipped file's is `stream`), and the
`data` element's form has no geometry or codec ([§8.5](../spec.md#85-the-description)). The file's
stored array says what they said, and the projection reads it there.
