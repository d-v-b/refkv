Changed 2026-11-04: a LAS X project is accepted ([§8](../../../../formats/lif/spec.md#8-las-x-documents)), where its documents matched
no signature. Its input is a file read as a store: the second signature of [§7.1](../../../../formats/lif/spec.md#71-detection), the
sibling table of [§8.2](../../../../formats/lif/spec.md#82-the-siblings), and the root's source metadata has the members `files` and
`not_presented`, and a `file` of `"set"`. The output of a LIF, LOF or LIFEXT file does not change.
