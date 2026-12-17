Changed 2026-12-07, with no change to any output: the Python host reads and writes the values it
handles as deep as they nest, within the caller's `json_depth`
([§1.10](../../zarrify.md#110-limits)): an HDF5 attribute's floats, the non-finite numbers of
VirtualiZarr's layout, a stored type, a document a layout's output is checked by and its
consolidated copy, compared, and the
documents read back through zarr and kerchunk. Past the interpreter's own nesting such a value had
raised an error that no limit could lift.
