Changed 2026-11-04: images of one Magnification are a level's focal planes, presented as a `z` axis
ordered by their focal offset, tag 65424, and no longer rejected ([§2](../../../../formats/ndpi/spec.md#2-the-source),
[§3](../../../../formats/ndpi/spec.md#3-levels), [§4](../../../../formats/ndpi/spec.md#4-the-image)); every kept level has the same offsets, those whose levels hold
the most pixels, and every other image is left out with its reason, in the root's source metadata
with the offsets ([§5](../../../../formats/ndpi/spec.md#5-source-metadata)); a level's planes share one chunk grid
([§7](../../../../formats/ndpi/spec.md#7-ndpi-profile)).
