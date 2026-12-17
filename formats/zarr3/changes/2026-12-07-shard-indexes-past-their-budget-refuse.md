Changed 2026-12-07: described in full, the shards' indexes a store's sharded arrays have take at
most the budget `zarr3.max_shard_indexes` (2^24 bytes) together; past it the store is refused,
naming it (`budget: the shards' indexes take more than 16777216 bytes (limit
"zarr3.max_shard_indexes")`), and with it raised each array's units are its inner chunks
([stored-arrays.md](../stored-arrays.md)). An array whose indexes took the store past 2^24 bytes,
or one shard's index past it, had kept its shards as its units. `zarrify` reads no shard index, so
its outputs do not change.
