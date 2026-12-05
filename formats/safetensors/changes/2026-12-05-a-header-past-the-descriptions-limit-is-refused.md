Changed 2026-12-05: a header whose tensors' descriptions pass the descriptions' limit (at its
default, more than 2^23 axes in all) is refused, naming the limit `descriptions` ([stored-arrays.md](../stored-arrays.md));
raised, every tensor is described. Before, tensors past it had no grid, or the file kept no
descriptions.
