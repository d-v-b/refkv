Changed 2026-12-07: the test of OME-NGFF 0.4 is this profile's detector, made before the store is
read ([§11](../spec.md#11-ome-zarr-profile)); the store's run is given the documents it read, and
makes the test again. A store named as `ome-zarr` that the test does not find OME-NGFF 0.4 in is
rejected by the core, with the message the Python binding gave, in every binding. The output of an
OME-Zarr store is unchanged but for its summary's `batches` (spec/zarrify.md's fragment of this
date).
