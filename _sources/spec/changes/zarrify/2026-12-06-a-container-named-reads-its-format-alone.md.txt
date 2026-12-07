Changed 2026-12-06: an input named as a container's profile, the profile a specialization's
registry entry names as its `chosen_by`, is read as the container's format alone
([§1.7](../../zarrify.md#17-named-inputs-and-layouts)). A file named as `hdf5` that is an Imaris or
H5J file was read by the IMS or H5J profile, and a store named as `zarr2` that holds OME-NGFF 0.4
metadata by the OME-Zarr profile; each is now read by the profile named, as a file named as `tiff`
already was. The output of an input whose profile is not named, or is named as a specialization's,
is unchanged.
