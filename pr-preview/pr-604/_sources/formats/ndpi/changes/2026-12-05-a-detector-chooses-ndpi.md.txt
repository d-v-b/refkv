Changed 2026-12-05, with no change to an unnamed input's output but for its summary's `planner`
counts: the detection test is this profile's detector, tested before the TIFF profile's signature
([§7](../spec.md#7-ndpi-profile)), not a test the TIFF profile makes while reading. A file named as `ndpi`
is rejected by TIFF's header checks, or, when the test does not match it, with `not an NDPI file: …`.
