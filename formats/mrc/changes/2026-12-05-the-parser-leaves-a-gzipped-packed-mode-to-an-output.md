Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§8.4](../spec.md#84-gzipped-files) leaves the rejection of a gzipped file of a packed mode whose
`nx × bits` is not a multiple of 8 to an output of the convention, so the parser reads such a file. A
file that this and also another rule reject may be rejected with the other's reason.
