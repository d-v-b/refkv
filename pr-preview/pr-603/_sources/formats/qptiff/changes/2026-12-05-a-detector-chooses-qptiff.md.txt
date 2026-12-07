Changed 2026-12-05, with no change to an unnamed input's output but for its summary's `planner`
counts: the detection test is this profile's detector, tested after NDPI's and before the TIFF
profile's signature ([§7](../spec.md#7-qptiff-profile)), not a test the TIFF profile makes while
reading; it reads the header itself. A file named as `qptiff` is rejected by TIFF's header checks,
or, when the test does not match it, with `not a QPTIFF file: …`.
