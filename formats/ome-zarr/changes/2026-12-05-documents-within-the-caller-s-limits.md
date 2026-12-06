Changed 2026-12-05: as for Zarr v2, whose parser reads the store
([zarr2/changes](../../zarr2/changes/2026-12-05-documents-within-the-caller-s-limits.md)), a node's
documents are read within the caller's limits `json_bytes` and `json_depth`
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)), and where one past them rejects the
input, it is a budget error naming the limit, its message `budget: <key>: ... (limit "json_bytes")`
or `(limit "json_depth")` in place of `<key>: ...`; an array below the root is left out past 2^24
bytes or 256 levels whatever the caller's limits, as before. No OME-Zarr input's output changes.
