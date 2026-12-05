Changed 2026-12-04: [§6](../../stored-array.md#6-in-the-ir) gives what a file grafted into a file
(an H5J channel's MP4 file) does to its ids, descriptions and rows; its chains are found in the
table by value. Before, they were appended, so that two equal ones failed the parse unless a
fallback dropped one.
