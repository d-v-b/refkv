Changed 2026-12-07: the 2^20 (1048576) bytes of a JPEG strip without McuStarts read for its frame
header are the budget `ndpi.max_frame_read`, and the 2^16 (65536) bytes of a JPEG XR level's first
stream read for its header are the budget `ndpi.max_stream_read` alone
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§7](../spec.md#7-ndpi-profile)).
A frame header that continues past its budget within the strip refuses the input (`budget: the JPEG
frame header of the NDPI strip at <offset> continues past the 1048576 bytes read for it (limit
"ndpi.max_frame_read")`), where the strip had been read as one with no frame header to read; a JPEG
XR header past 65536 bytes refuses the input with the budget error
(`budget: an NDPI level's JPEG XR stream's container header continues past the 65536 bytes read for
it (limit "ndpi.max_stream_read")`), where it had been rejected without the budget's prefix whatever
the caller's budget. With either budget raised the header is read. The description's `jpegxr`
loses `past_limit`, which no description now holds. No fixture's output changes.
