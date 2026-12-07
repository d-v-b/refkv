Changed 2026-12-05: refkv's convention rejects a `z`, `t` or `c` dimension of more than 1 value at a
coordinate the image does not present (it presents, of each meaning, the first dimension by
coordinate whose coordinate is a tile record's and not the level's), and a tile record's coordinate
that no dimension describes and whose size is more than 1 ([§4.1](../spec.md#41-the-pyramid),
[§9.3](../spec.md#93-tiles-and-levels)); the parser still reads such a slide. In both, the tiles of
the coordinate's values would have the keys of one chunk, and all but one were missing from the
output, which was accepted. The profile rejects a tile file that sets `use_pyramid` with two
coordinates per tile, the column and the row ([§9.2](../spec.md#92-the-tile-files)): the row was read
as the level, so tiles were placed in the wrong level or outside every level. Such a file of one row
was read correctly before and is now rejected too. A stack with several samples per pixel whose only
`c` dimension is at the level's coordinate is now accepted, where it was rejected as having several
samples per pixel and several channels. An input already rejected may now get one of these messages first.
No other input's output changes.
