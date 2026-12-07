Changed 2026-12-07: a deflated member's NPY header that ends past byte 2^20 of its stream refuses
the input, as past the budget `npy.max_inflated_header`, naming it (`budget: a deflated member's NPY
header ends at byte <end> of its stream, past 1048576 (limit "npy.max_inflated_header")`), where the
member had been not presented, with the reason `header`; with the budget raised it is read
([§8.3](../spec.md#83-the-archive)).
