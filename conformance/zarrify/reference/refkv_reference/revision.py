"""The revision of spec/zarrify.md the frozen reference implements, which its roots record:
20, the last before the IR mirror became TIFF's, ND2's and CZI's `vzip_source`
(revision 21). The reference is frozen at it; the shipped code records no revision
(https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md#revision-29-no-recorded-revision-the-profile-registry), and compare.py drops the one a
reference root records (HARNESS.md)."""

REVISION = 20

# The revision the frozen NIfTI profile records: 25, the last before the IR mirror became
# NIfTI's `vzip_source` (revision 26).
REVISION_25 = 25

# The revision the frozen DICOM profile records: 25, the last before the IR mirror became
# DICOM's `vzip_source` (revision 26).
DICOM_REVISION = 25

# The revision the frozen IMS profile records: 25, the last before the IR mirror became
# IMS's `vzip_source` (revision 26).
IMS_REVISION = 25
# The revision the frozen SAFE, Zarr v2, N5 and OME-Zarr profiles implement (and the other store profiles
# that move onto the IR in revision 26): 25, the last before the IR mirror became their `vzip_source`.
STORES_REVISION = 25
