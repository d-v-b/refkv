Changed 2026-12-05: a limit on how deep an input nests bounds that depth alone
([§1.10](../../zarrify.md#110-limits)): an input as deep as a raised `json_depth`, `vsi.max_depth`,
`dicom.max_depth`, `nd2.lv_depth` or `safe.max_xml_depth` allows is read, described and written as a
shallow one is in a native build, where the limit refuses an input past it (a part a format reads
around keeps its fixed bound, [§1.10](../../zarrify.md#110-limits)); the wasm32 module reads within
its own stack. Python's reader of a store's documents (`refkv.host.parse_json`) reads a document
nested past the default depth of [§1.6](../../zarrify.md#16-json-documents), which only a raised
`json_depth` lets through, with the Rust core's reader, to the same values; it rejects such a
document that is not valid JSON in that reader's words (`invalid JSON: <why> at byte <n>`). Python's
host reads a run's description, an IR's forms and stored arrays, and an output's documents as deep,
to the values `json.loads` gives, and writes them as `json.dumps` does. No message changes, and no
output of an input within the defaults changes.
