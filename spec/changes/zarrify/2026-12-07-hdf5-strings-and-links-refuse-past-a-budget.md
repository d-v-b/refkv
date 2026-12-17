Changed 2026-12-07: an HDF5 dataset of strings or references past `hdf5.max_strings` or
`hdf5.max_storage_bytes`, and an HDF5 store's linked file whose hierarchy passes a limit, are no
longer bounds read around ([§1.10](../../zarrify.md#110-limits)): each refuses the source, naming the
limit, and with it raised is read and followed (formats/hdf5/spec.md
[§8.3](../../../formats/hdf5/spec.md#83-checks), [§8.6](../../../formats/hdf5/spec.md#86-external-files)).
