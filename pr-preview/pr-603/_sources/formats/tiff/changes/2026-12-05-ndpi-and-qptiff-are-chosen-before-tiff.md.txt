Changed 2026-12-05: the NDPI and QPTIFF detectors are tested before this profile's signature
([§7](../spec.md#7-tiff-profile)), and a file this profile reads is read as TIFF's alone. A file named as
`tiff` that one of those detectors matches is now read as TIFF, not as NDPI or QPTIFF. Each file of
a set read as a store ([§7.4](../spec.md#74-several-files)) is read as TIFF's too, without the NDPI and
QPTIFF tests, so the `reads` counts in such a set's summary change; its layout and references do
not.
