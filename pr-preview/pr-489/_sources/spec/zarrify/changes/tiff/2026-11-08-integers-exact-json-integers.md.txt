Changed 2026-11-08, with no change to the convention's own rules: the mirror's view shows a tag's
integer past 2^53 − 1 (a LONG8 or IFD8 value) as a JSON integer, exact, where it was
`{"$vz": "int", "v": digits}` ([TIFF's source model](../../../../design/source-models/tiff.md#elements),
[conventions §8.7](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#87-the-view)). The mirror of a file with such a value
changes.
