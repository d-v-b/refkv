Changed 2026-12-05: a file's profile is chosen before it is read, and apart from that reading
([§1.2](../../zarrify.md#12-input)). A profile may state a detector, a test that reads ranges past the
first bytes, in place of a signature; a profile a signature or detector chose hands the file to
no other but one with neither (`chosen_by`). NDPI and QPTIFF now have detectors, tested before
TIFF's signature, so a file named as `tiff` is read as TIFF even when one of them would match it
([§1.7](../../zarrify.md#17-named-inputs-and-layouts)). The output of an unnamed file is unchanged
but for its summary's `planner` counts, since the detectors' reads are made before the run; a TIFF
set read as a store has other `reads` counts in its summary (formats/tiff's fragment of this
date). The implementations now test the late signatures on `L` before testing a gzip member's
inflated bytes, as this section says: they had tested them on `H` alone when `H` was a gzip
member's.
