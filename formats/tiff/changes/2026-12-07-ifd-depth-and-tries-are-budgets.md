Changed 2026-12-07: the depth of 4 below the main chain to which IFDs are read, and the 10000
offsets tried for the IFDs pointer tags lead to, are the budgets `tiff.max_depth` and
`tiff.max_tries` ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits),
[§7.1](../spec.md#71-reading), [source-model.md](../source-model.md#which-ifds)). An IFD at that
depth with SubIFDs, or with a pointer tag whose offset is within the file and not an IFD read,
refuses the input (`budget: the IFD at <offset> leads to IFDs more than 4 levels below the main
chain (limit "tiff.max_depth")`), and so does the 10001st offset tried (`budget: more than 10000
offsets tried for the IFDs pointer tags lead to (limit "tiff.max_tries")`); with the budget raised
they are read. An offset such an IFD's pointer gives that an earlier pointer tried and found no IFD
at is tried again, not refused: raising the budget would read nothing new there. Past either, the IFDs had been left out of the IR whatever the caller's limits. The
fixtures that tried more than 10000 offsets now refuse, renamed `edge_reject_pointer_limit.tif` and
`edge_reject_pointer_tries.tif`; no other output changes.
