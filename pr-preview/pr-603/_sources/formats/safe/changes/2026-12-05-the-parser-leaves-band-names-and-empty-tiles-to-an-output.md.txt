Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§8.5](../spec.md#85-rejection-and-limits) leaves the rejections of a band name that is not ASCII
letters and digits or that another band file of its resolution has
([§2.5](../spec.md#25-band-files)), and of a band file's chunks whose empty tiles are too long or
whose image area reaches beyond 2^32 − 1 ([§8.6](../spec.md#86-chunks)), to an output of the
convention, so the parser reads such a product. A product that one of these and also another rule
reject may be rejected with the other's reason.
