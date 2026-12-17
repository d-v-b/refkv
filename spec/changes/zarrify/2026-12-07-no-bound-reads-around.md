Changed 2026-12-07: [§1.10](../../zarrify.md#110-limits) drops its bounds read around. The
fixed bounds that marked a part of the description unread, left a node out, or kept a part as bytes,
whatever the caller's limits, are budgets that refuse the source past them, or are gone; with the
limit raised the source is read in full. No bound changes how a source within the limits is parsed
or described.
