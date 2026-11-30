Changed 2026-11-29: every output references the source's bytes under `refkv_source`
([conventions §8](../../../conventions.md#8-the-sources-bytes)) in place of the source's IR mirror
([§1.1](../../../zarrify.md#11-output-and-equivalence)); no input is rejected any longer for a
mirror that would pass its budget, and the references to the source's bytes are not counted in the
references' budget ([§1.2](../../../zarrify.md#12-input)). A store's empty objects are recorded in
`refkv_source`'s member `empty` ([§1.4](../../../zarrify.md#14-store-inputs)), and a file read as a
store references each file it found ([§1.8](../../../zarrify.md#18-files-read-as-stores)). The budgets of refkv's parse, which conventions [§8.3](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#83-column-runs) and [§8.9](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#89-stores) gave beside the mirror's, are now
[§1.2](../../../zarrify.md#12-input)'s **Budgets**, and the limit of 2^24 objects a store has is in
[§1.4](../../../zarrify.md#14-store-inputs); neither changes. [§1.9](../../../zarrify.md#19-sources-beside-the-input)'s **Pins** no longer says a sibling has an `etag` pin, which no implementation wrote: like every object of a file read as a store, it has a `size` pin only.
