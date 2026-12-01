Changed 2026-11-04: an OME-TIFF whose `TiffData` elements name several files is one image across
them, and a Micro-Manager stack's index maps give its planes, in one file or several
([§7.4](../../../../formats/tiff/spec.md#74-several-files), [§7.5](../../../../formats/tiff/spec.md#75-micro-manager-stacks)). A Micro-Manager file presented one
plane before, and a file that names others was rejected.
