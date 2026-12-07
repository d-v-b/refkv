Changed 2026-12-07, with no change to any output within the defaults: the limits of the layout
`refkv.experimental-virtualizarr` on an HDF5 file are the profile's budgets, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§8.3](../spec.md#83-checks)): its
work, links followed, of at most 8 times the work of presenting the file's own nodes and parsing
its links' paths (or of 2^23 units, where that is more), `hdf5.layout_work` (`budget: an HDF5 file
whose presentation, its links followed, takes more than <n> times the work ... (limit
"hdf5.layout_work")`, where the same bound had been a rejection of the layout), and nodes at
most 64 groups deep, `hdf5.layout_depth` (`budget: an HDF5 node presented more than <n> groups deep
(limit "hdf5.layout_depth")`, where `a link that presents an HDF5 node more than <n> groups deep`
had been). Either refuses the input as `BudgetExceeded` naming the budget, where the layout's
rejection had been, and with it raised the file is presented; `RefkvParser` does not write refkv's
own output in its place. The depth now counts every node presented, the file's own as well as
those its links reach, where the file's own nodes had raised it: a file whose own nodes are more
than 64 groups deep, read with `hdf5.walk_depth` raised, takes `hdf5.layout_depth` raised too.
