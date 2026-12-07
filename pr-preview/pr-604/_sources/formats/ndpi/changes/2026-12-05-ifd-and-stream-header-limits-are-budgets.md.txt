Changed 2026-12-05: in an NDPI file, the 100000 IFDs read and the 2^16 bytes of a JPEG XR level's
first stream read for its header are the budgets `ndpi.max_ifds` and `ndpi.max_stream_read`, which
a caller sets ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). An input past one is
a budget error naming it, Python's `BudgetExceeded`: the message `too many IFDs` is `budget: more
than <limit> IFDs (limit "ndpi.max_ifds")`, the limit in force in decimal (by default 100000), and
a raised `ndpi.max_ifds` reads more IFDs. A JPEG XR stream's header is read within the 2^16 bytes
whatever `ndpi.max_stream_read` is; where the caller's budget is lower, a header past it refuses the
input with `budget: an NDPI level's JPEG XR stream's container header continues past the <limit>
bytes read for it (limit "ndpi.max_stream_read")`, and a header past 2^16 bytes, which was rejected
as `an NDPI level's JPEG XR stream has no container header with a pixel format and size`, is
rejected as `an NDPI level's JPEG XR stream's container header continues past the 65536 bytes read
for it`; a header that is not there to read keeps the rejection ([§7](../spec.md#7-ndpi-profile)).
The description's `jpegxr` gains `past_limit`, true, only for a header past 2^16 bytes
([§7.1](../spec.md#71-the-description)). No NDPI input's output changes, nor any description of
one whose header is read.
