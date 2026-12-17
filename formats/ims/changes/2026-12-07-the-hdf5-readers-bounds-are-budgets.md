Changed 2026-12-07: an object header of more than 1000 blocks, and a version 2 B-tree more than 16
levels deep, refuse the input wherever the walk reads them, naming the HDF5 reader's budgets
`hdf5.max_header_blocks` and `hdf5.max_btree2_depth`, which a caller raises
([§7.2](../spec.md#72-object-headers)); with them raised the structure is read. The first had been
the rejection `too many object header blocks`, and the walk had read past either as if it did not
read, leaving its bytes gaps. No input within the defaults changes.
