Changed 2026-11-04: Bits Allocated 1 is admitted for native pixel data
([§3](../../../../formats/dicom/spec.md#3-the-image)), its array `bool` through zarr-extensions' bit-packing `packbits`
([§4](../../../../formats/dicom/spec.md#4-output)), each frame a chunk where every frame starts on a byte, else one chunk
([§7.5](../../../../formats/dicom/spec.md#75-frames)).
