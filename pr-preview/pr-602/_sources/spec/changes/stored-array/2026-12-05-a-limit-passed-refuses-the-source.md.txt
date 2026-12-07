Changed 2026-12-05: a source whose descriptions or chunk map pass their limits is refused, a budget
error naming the limit (`descriptions` or `rows`), which a caller may raise
([§6](../../stored-array.md#6-in-the-ir), **Limits**). Before, an array past a limit fell back (no
grid, chains, unit parameters, stored type or rows), and a source whose fallen-back descriptions
did not fit kept none and was marked `undescribed`. The JSON form has no `undescribed` member any
more ([§2.5](../../stored-array.md#25-the-json-form)), and the checks of that mark are gone
([§5](../../stored-array.md#5-checks)). A graft charges a file's descriptions and rows to the
store's limits, and a store a file passes them in is refused.
