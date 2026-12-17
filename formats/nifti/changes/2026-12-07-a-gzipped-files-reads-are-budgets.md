Changed 2026-12-07: a gzipped file's extension chain is read to its end, within the budget
`nifti.gzip_chain` (2^20 bytes), and the file's first bytes that inflate to its header and chain
within the budget `nifti.gzip_window` (2^24 bytes) ([§7.4](../spec.md#74-gzipped-files)). Past
either the input is refused, naming it, where the chain past its first 1 MiB had been left out of
the description's `extensions`, and a stream whose first 16 MiB did not inflate as far as wanted had
been taken to end there; with the budget raised it is read in full.
The chain is refused when the bytes read hold more than the budget of it, so a stream that ends
inside an extension whose `esize` is past the budget is read to where it ends, and a chain of exactly
the budget's bytes is read.
