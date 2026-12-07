Changed 2026-12-05, with no change to which inputs refkv's output rejects:
[§9.3](../spec.md#93-tiles-and-levels) leaves two rejections, of a dimension the layout cannot
place and of samples per pixel with several channels, to an output of the convention, so the parser
reads such a slide. An input that one of these and also another rule reject may be rejected with
the other's reason.
