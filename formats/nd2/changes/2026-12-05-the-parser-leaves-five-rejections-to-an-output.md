Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§7.2](../spec.md#72-rejection) leaves five rejections to an output of the convention, of more than
1024 components, two loops of one kind, more than 2^16 positions or 2^20 positions × components,
and a scale or stage translation that is not finite, so the parser reads such a file. A file that
one of these and also another rule reject may be rejected with the other's reason.
