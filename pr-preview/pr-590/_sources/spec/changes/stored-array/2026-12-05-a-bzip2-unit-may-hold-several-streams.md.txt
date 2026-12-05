Changed 2026-12-05: the `bzip2` codec's unit may hold several bzip2 streams one after another, as
the `gzip` codec's may hold several members, and decodes to their bytes joined
([§3.2](../../stored-array.md#32-the-list)). A NRRD file's bzip2 data is such a unit.
