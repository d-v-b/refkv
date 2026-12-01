Changed 2026-11-04: `byte skip` with the gzip encoding is read, as the bytes a `refkv.skip` codec
passes over in the decompressed data ([§4.1](../../../../formats/nrrd/spec.md#41-the-array)), where the profile rejected it; −1
stays rejected ([§8.2](../../../../formats/nrrd/spec.md#82-the-fields)).
