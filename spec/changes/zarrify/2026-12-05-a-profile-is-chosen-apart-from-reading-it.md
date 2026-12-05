Changed 2026-12-05: a file's profile is chosen before it is read, and apart from that reading
([§1.2](../../zarrify.md#12-input)). A profile may state a detector, a test that reads ranges past the
first bytes, in place of a signature; the chosen profile never chooses another. NDPI and QPTIFF now
have detectors, tested before TIFF's signature, so a file named as `tiff` is read as TIFF even when
one of them would match it ([§1.7](../../zarrify.md#17-named-inputs-and-layouts)). The output of an
unnamed input is unchanged but for its summary's `planner` counts, since the detectors' reads are
made before the run.
