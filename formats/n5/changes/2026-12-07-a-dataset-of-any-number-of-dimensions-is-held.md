Changed 2026-12-07: the parser holds a dataset whatever its number of dimensions, and the bound of
32 on them is the projection's, of the arrays it presents, from the source model's
`max_dimensions` ([§3](../spec.md#3-datasets)). A container with a dataset of more than 32
dimensions is still rejected, with the same message (`<path>: dimensions <dimensions> is not 1 to 32
sizes`), by the projection, where the parser had rejected it before holding its documents. No
output or rejection message changes.
