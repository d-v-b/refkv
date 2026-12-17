Changed 2026-12-07: an array whose document's `shape` has more than 32 sizes is a stored array,
described in the IR as every other is ([stored-arrays.md](../stored-arrays.md)): its document's
length bounds its axes, within the budget `json_bytes`. Such an array had been left out of the
stored arrays. The profile still presents no array of more than 32 axes, so outputs do not change.
