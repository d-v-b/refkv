# QPTIFF's source model

The elements of a QPTIFF source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/qptiff/schema.json`.

A QPTIFF's IR is a TIFF's: its elements, which IFDs, its values are
[TIFF's source model](../tiff/source-model.md). Every QPI description, the ScanProfile included, is a value of its
IFD's ImageDescription.
