Changed 2026-12-05: the 64 resolution levels, the 100000 datasets of every level, time point and
channel, and the 4096 rounds of dependent reads are the budgets `ims.max_levels`, `ims.max_datasets`
and `ims.max_rounds`, which a caller raises
([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits), [§2.2](../spec.md#22-the-imaris-layout),
[§7.7](../spec.md#77-rejection)). An input past one is a budget error naming it, Python's
`BudgetExceeded`, in place of a rejection no caller could raise: the messages `more than <n>
resolution levels`, `more than <n> datasets` and `more than <n> rounds of dependent reads` gain the
prefix `budget: ` and the suffix ` (limit "ims.<key>")`. No IMS input's output changes.
