Changed 2026-12-07: an array whose document's `shape` has more than 32 sizes is a stored array,
described in the IR as every other is ([stored-arrays.md](../stored-arrays.md)): its document's
length bounds its axes, within the budget `json_bytes`. Such an array had been left out of the
stored arrays. The profile still presents no array of more than 32 axes, so outputs do not change.
The parser's walk of the nodes bounds no array's axes either: a root array of more than 32 is held
in the IR, and only the projection's walk, from the source model's `max_dims`, refuses it (the
store's rejection, its message unchanged) or leaves out such an array below the root, as before.
