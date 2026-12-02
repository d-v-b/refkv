Changed 2026-12-02: a file whose superblock's root object is not a group is rejected
([§8.3](../spec.md#83-checks)), and [§2.2](../spec.md#22-paths) names the root as the exception to
what is not presented. Such a file gave a hierarchy without its root, which
[§9](../spec.md#9-attributes) does not allow, or, when the root was a dataset the hierarchy would
present, failed with an internal error. A file an external link names whose root is not a group no
longer reads as HDF5, so the link is recorded and not followed ([§8.6](../spec.md#86-external-files)):
a link to `/` of a file whose root is a dataset was presented as an array, or, for a dataset of
references, recorded among what its group does not present (`external_reference`). The output of a
file whose root is a group is unchanged, but for such links.
