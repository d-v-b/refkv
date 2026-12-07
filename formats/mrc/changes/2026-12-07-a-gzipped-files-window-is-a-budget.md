Changed 2026-12-07: the first bytes of a gzipped file that inflate to its header are read within the
budget `mrc.gzip_window` (2^24 bytes) ([§8.4](../spec.md#84-gzipped-files)): past it the input is
refused, naming it, where a stream whose first 16 MiB did not inflate to the header had been taken
to end there; with the budget raised it is read in full.
