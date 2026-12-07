Changed 2026-12-07: in the directory form, the profile reads every XML document whole and the IR
holds each one, where it read only those of at most 65536 bytes (`safe.max_held_xml`, removed) and
referenced the rest; the run's `bytes_read` bounds the reads ([§8.2](../spec.md#82-objects-and-reading)).
The summary's `heldXml` counts the larger documents, the datastrip metadata among them, which
`otherObjects` no longer counts; the output still references every document whole.
