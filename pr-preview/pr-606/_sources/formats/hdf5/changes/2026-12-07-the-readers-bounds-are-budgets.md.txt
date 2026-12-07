Changed 2026-12-07: the HDF5 reader's bounds are budgets, which a caller raises
([§8.3](../spec.md#83-checks)): the 1000 blocks of an object header, `hdf5.max_header_blocks`
(`budget: an object header of more than <n> blocks`, where `too many object header blocks` had been
a rejection), a version 2 B-tree's depth of 16, `hdf5.max_btree2_depth` (`budget: a version 2 B-tree
more than <n> levels deep`, where `version 2 B-tree depth <d>` had been), and datatypes nested 16
levels deep, `hdf5.max_datatype_depth` (`budget: datatypes nested more than <n> levels deep`, where
`datatypes nested too deep` had been). A structure past one refuses the input wherever it is read,
naming the budget, and with it raised is read: the walk had read past such a structure as if it
did not read, leaving its bytes gaps and its subtree out, and an attribute or a dataset that the
strict reading did not reach had been described as not read; an H5J file's test had found such a
file not to be H5J's. The stored type of a dataset whose datatype passes the budget refuses the
input where it had been left out. A file a link names that does not read as HDF5 is still not
followed: past every budget, that is a file that is not valid HDF5 ([§8.6](../spec.md#86-external-files)).
No input within the defaults changes.
