Changed 2026-10-26, with no change to any output: the layout is tabulated, its entries in
[Layout](../../../../formats/tiff/spec.md#layout) and its types in type tables
([conventions §11.5](../../../conventions.md#115-layout-tables)); the QPTIFF convention shares
[`TiffRoot`](../../../../formats/tiff/spec.md#type-tiffroot) and [`TiffChunk`](../../../../formats/tiff/spec.md#type-tiffchunk); and a tile's or strip's recipe
frames it with the IFD's JPEG prefix whenever that prefix is not empty (the Adobe marker of 3
samples included, with or without JPEGTables) and the tile is more than 2 bytes, as refkv
already wrote ([TIFF's source model](../../../../design/source-models/tiff.md#elements)).
