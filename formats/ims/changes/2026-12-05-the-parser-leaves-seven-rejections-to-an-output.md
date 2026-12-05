Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§7.7](../spec.md#77-rejection) leaves seven rejections to an output of the convention, of filters
that are not a pipeline the profile presents, an image dataset's chunk whose filter mask is not 0,
a datatype the table does not give, datasets of different data types, datasets of one level that
differ in image size, chunk shape or filters, a level of more than one z plane where level 0 has
one, and an infinite extent, so the parser reads such a file. The description changes for every
file ([§7.10](../spec.md#710-the-description)): each dataset gains its `datatype`, `image_size`,
`chunk`, `filters` and `masked`; `levels` and `datatype` are the first dataset's; and a datatype's
`class` and `size` may be any, its `byte_order` null for a class other than 0 or 1. A file that
one of these and also another rule reject may be rejected with the other's reason.
