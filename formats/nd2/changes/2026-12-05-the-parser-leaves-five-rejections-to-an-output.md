Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§7.2](../spec.md#72-rejection) leaves the rejections of more than 1024 components, of two loops of
one kind, of more than 2^16 positions or 2^20 positions × components, of a scale that is not finite
and of a stage translation that is not finite to an output of the convention, so the parser reads
such a file. [§4.3](../spec.md#43-output) now states the last two, which the general rule of
arithmetic ([spec/zarrify.md §1.3](../../../spec/zarrify.md#13-arithmetic)) gave before. A file that
one of these and also another rule reject may be rejected with the other's reason.
