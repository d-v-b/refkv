Changed 2026-11-22: the `data` element's form gives the header's mode in its geometry in place of
the Zarr data type ([§5.3](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/zarrify/mrc.md#53-elements)): the projection decides the output's data
type from the header, as it did. The IR mirror of every file changes; no other output does.
