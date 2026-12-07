Changed 2026-12-07, with no change to any output: a held document of more than 4096 top-level
members is a value per member in the IR, as a shorter one is, in place of one value `json` of the
whole document ([the source model](../source-model.md#a-listed-store)); the IR's limits `records` and
`elements` bound how many it holds. A member named `json` is still escaped and indexed.
