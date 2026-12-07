Changed 2026-12-07: the parser holds a dataset whatever its number of dimensions, and the bound of
32 on them is the projection's, of the arrays it presents, from the source model's
`max_dimensions` ([§3](../spec.md#3-datasets)). A container with a dataset of more than 32
dimensions is still rejected, by the projection, where the parser had rejected it before holding its
documents: with the same message (`<path>: dimensions <dimensions> is not 1 to 32 sizes`) where that
is its only fault, and otherwise with the parser's message for the fault it finds first (a `blockSize`
of other than one size for each dimension, an unsupported `dataType`, a document past a budget, say),
as the parser now reads the rest of the container. No output changes.
