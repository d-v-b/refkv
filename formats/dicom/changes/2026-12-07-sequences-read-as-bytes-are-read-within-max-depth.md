Changed 2026-12-07: a sequence of defined length that would be its bytes should it break a rule, and
the elements after Pixel Data, are read within the budget `dicom.max_depth`, as the profile's
sequences are ([§5.2](../spec.md#52-the-datasets-as-json), [§7.3](../spec.md#73-datasets-and-sequences)):
an item nested deeper refuses the input (`budget: items nested more than 64 deep (limit
"dicom.max_depth")`), where it had made its sequence its bytes, or ended the elements after Pixel
Data, past 64 levels whatever the caller's limits; with the budget raised it is translated.
