Changed 2026-11-04: an array that cannot be presented is left out where it rejected the store, as
[the Zarr v2 convention](../../../../formats/zarr2/spec.md#34-arrays-that-are-not-presented) now says, and a group that needs
one to be OME is not OME, and is recorded ([§2.1](../../../../formats/ome-zarr/spec.md#21-groups-that-are-not-ome)).
