Changed 2026-12-04, with no change to any output: asked for its stored arrays in full (by
`refkv.build.read` or a plugin layout, never by `zarrify` alone), the parser reads the index of
each shard of a sharded array whose inner chunks it can describe, after the documents, in a round
of its own ([§7.2](../spec.md#72-reading), [§7.4](../spec.md#74-the-zip-form)), and the array's
stored units are then its inner chunks ([stored-arrays.md](../stored-arrays.md)): the chunk map,
and so `Parsed.manifest()`, has a row per inner chunk a shard holds, in place of the shard's.
