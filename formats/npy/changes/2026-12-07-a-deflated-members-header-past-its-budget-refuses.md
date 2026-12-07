Changed 2026-12-07: a deflated member's stream is inflated at most to the budget
`npy.max_inflated_header` (2^20 bytes) to read its NPY header, and a header that ends past it refuses
the input once the stream inflates that far, naming the budget (`budget: a deflated member's NPY
header ends at byte <end> of its stream, past 1048576 (limit "npy.max_inflated_header")`), where the
member had been not presented, with the reason `header`; with the budget raised it is read. A stream
that ends or is invalid before then leaves the member not presented, with the reason `header`, as
before ([§8.3](../spec.md#83-the-archive)).
