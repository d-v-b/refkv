Changed 2026-12-07: the test of OME-NGFF 0.4 is this profile's detector, made before the store is
read ([§11](../spec.md#11-ome-zarr-profile)); the store's run is given the documents it read, and
makes the test again. A store named as `ome-zarr` (which only the Python binding can name) that
the test does not find OME-NGFF 0.4 in is rejected by the core, with the message that binding
gave; the rejection now names the profile `ome-zarr` (`Rejected.format`), where it named none. A
store whose document the test cannot parse is not chosen as this profile's: the choice fails, and
the store is rejected unless its profile is named.
The output of an OME-Zarr store is unchanged, its summary's counts included.
