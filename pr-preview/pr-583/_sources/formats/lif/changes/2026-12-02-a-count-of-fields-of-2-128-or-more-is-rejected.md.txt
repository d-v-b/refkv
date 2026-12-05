Changed 2026-12-02: an image whose field dimensions' product is 2^128 or more is rejected, as one of
more than 65536 fields ([§7.3](../spec.md#73-rejection)). The product wrapped in 128 bits, so that a
file of such an image was accepted where it wrapped to at most 65536, with none of the image's series,
or with other series than the image has. The message gives any such count as that of 2^128 fields. No
other input's output changes.
