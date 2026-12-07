Changed 2026-12-05: the 2^26 bytes of the header are the budget `netcdf3.header_bytes`, which a
caller raises ([spec/zarrify.md §1.10](../../../spec/zarrify.md#110-limits)). The message of a
header past it, `budget: the header is more than <n> bytes`, gains the suffix
` (limit "netcdf3.header_bytes")`, and the error names the limit, Python's `BudgetExceeded`
([§7.4](../spec.md#74-checks)). No netCDF3 input's output changes.
