Changed 2026-11-16, with no change to any output: the IR mirror's text says what refkv's producer and
reader do where it said otherwise or nothing
([§8](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#8-the-ir-mirror)). Leaves that claim one byte are taken in order of
their start, and in canonical order only among those that start at one byte; one that overlaps the
last one kept becomes an alias of it
([§8.8](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#88-canonical-form)). A column names its column run by its position
among the rows of code 3 ([§8.2](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#82-the-table)). The leaves of one member of a
run lie within its stride, and the gaps a producer adds are named `gaps/` with their offset as name index
([§8.1](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#81-elements)). A producer may reject a source while it parses, with
`budget: more than N IR records` ([§8.3](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#83-column-runs)). In a store's IR, a
held object has children and a length, chunks of one size have no length column, and Zarr v3 and
Precomputed stores are named among the stores ([§8.9](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#89-stores)).
