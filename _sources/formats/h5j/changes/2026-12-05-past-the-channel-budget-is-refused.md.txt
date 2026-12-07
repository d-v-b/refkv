Changed 2026-12-05: a file the HDF5 profile took for an H5J file that has more channels than the
budget `h5j.max_channels` (1024) is refused with its budget error, `budget: more than <n> channels
(limit "h5j.max_channels")`, which the caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)), where it was the HDF5 profile's and
had its output ([§8.1](../spec.md#81-choosing-the-profile), [§8.3](../spec.md#83-checks)). A file
with no channel to present is still the HDF5 profile's. No fixture's output changes.
