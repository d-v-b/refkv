Changed 2026-12-05: in an NDPI file, the 100000 IFDs read and the 2^16 bytes of a JPEG XR level's
first stream read for its header are the budgets `ndpi.max_ifds` and `ndpi.max_stream_read`, which
a caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). An input past one is
a budget error naming it, Python's `BudgetExceeded`, in place of a rejection no caller could raise:
the message `too many IFDs` gains the prefix `budget: ` and the suffix ` (limit "ndpi.max_ifds")`,
and a header that continues past the bytes read for it, which was rejected as `an NDPI level's JPEG
XR stream has no container header with a pixel format and size`, now gives that message with the
prefix `budget: ` and the suffix ` (limit "ndpi.max_stream_read")`; a header that is not there to
read keeps the rejection ([§7](../spec.md#7-ndpi-profile)). The description's `jpegxr` gains
`past_limit`, true, only for a header past those bytes ([§7.1](../spec.md#71-the-description)). No
NDPI input's output changes, nor any description of one whose header is read.

Each budget's message states the limit in force, the caller's or else the default, in decimal:
`too many IFDs` is `more than <limit> IFDs` (by default 100000), and a header past the bytes read
for it gives `an NDPI level's JPEG XR stream's container header continues past the <limit> bytes
read for it` (by default 65536) in place of the message of a header not there to read.
