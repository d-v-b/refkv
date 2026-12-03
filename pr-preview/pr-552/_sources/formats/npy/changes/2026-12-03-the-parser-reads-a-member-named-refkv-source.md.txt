Changed 2026-12-03, with no change to any output but its summary: the parser reads a `.npz` member
`refkv_source.npy` as any other, and the projection leaves its array out, with the reason `reserved`
as before ([§8.6](../spec.md#86-the-description)). The IR and the description hold the member's
header and array, and the summary's counts of elements, reads and bytes read include them. An archive whose only
member that can be presented is `refkv_source.npy` has a description, and the projection rejects it
with the same message. Where no member can be presented, the message names the reason the parser
found for `refkv_source.npy`, such as `header`, and no longer `reserved`.
