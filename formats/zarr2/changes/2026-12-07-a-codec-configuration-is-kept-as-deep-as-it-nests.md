Changed 2026-12-07: a codec the IR's list has no name for keeps its configuration in the stored
array's description ([spec/stored-array.md §7](../../../spec/stored-array.md#7-the-formats)) when
it nests past 128 levels within `json_depth`, where it had been left out. No input of the manifest
nests that deep, so no output of it changes.
