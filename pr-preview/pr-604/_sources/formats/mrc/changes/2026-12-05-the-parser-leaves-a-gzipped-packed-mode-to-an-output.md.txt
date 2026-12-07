Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§8.4](../spec.md#84-gzipped-files) leaves the rejection of a gzipped file of a packed mode whose
`nx × bits` is not a multiple of 8 to an output of the convention, so the parser reads such a file.
Every other rule is still checked first, as before. [§8.5](../spec.md#85-the-description) no longer
says that the `data` element's form names a data type: it gives the mode, as it has since 2026-11-22.
