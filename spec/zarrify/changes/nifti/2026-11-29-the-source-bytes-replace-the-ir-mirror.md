Changed 2026-11-29: the file's IR mirror leaves `refkv_source` ([§5](../../../../formats/nifti/spec.md#5-source-metadata),
[conventions §8](../../../conventions.md#8-the-sources-bytes)). A file input's bytes are
referenced whole at `refkv_source/file`, and the root's `source` gives the file's size as `size`; a
header-and-image pair ([§7.5](../../../../formats/nifti/spec.md#75-header-and-image-pairs)) has its header file, and
its image file unless a chunk references it whole, at `refkv_source/objects/<k>`, and an empty image
file's key in the member `empty` of `refkv_source`'s source metadata. `refkv_source` declares the
convention only then. The extension chain and the text ecodes are now defined in
[§7.1](../../../../formats/nifti/spec.md#71-header). The rejection of a header file over 2^24 bytes ([§7.5](../../../../formats/nifti/spec.md#75-header-and-image-pairs)) now ends "which the profile reads whole", not "which the mirror holds".
