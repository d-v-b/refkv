Changed 2026-12-05, with no change to which inputs refkv's output rejects, nor to any output but its
summary: the parser reads a `.npz` member whose name without `.npy` is not a Zarr node name (empty,
`.` or `..`, holding a `/`, starting with `__`, or `zarr.json`) as any other, and the projection leaves
its array out, with the reason `name` as before ([§8.6](../spec.md#86-the-description)). The IR and
the description hold the member's header and array, where they can be read, and the summary's counts
of elements, reads and bytes read include them. An archive whose only members that can be presented
have such names has a description, and refkv's convention rejects it, before the run is done, with
the same message. Where no member can be presented,
the parser's message names the reason it found for such a member, such as `method`, and no longer
`name`.
