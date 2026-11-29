Changed 2026-11-29: every output references the source's bytes under `refkv_source`
([conventions §8](../../../conventions.md#8-the-sources-bytes)) in place of the source's IR mirror
([§1.1](../../../zarrify.md#11-output-and-equivalence)); no input is rejected any longer for a
mirror that would pass its budget, and the references to the source's bytes are not counted in the
references' budget ([§1.2](../../../zarrify.md#12-input)). A store's empty objects are recorded in
`refkv_source`'s member `empty` ([§1.4](../../../zarrify.md#14-store-inputs)), and a file read as a
store references each file it read ([§1.8](../../../zarrify.md#18-files-read-as-stores)).
