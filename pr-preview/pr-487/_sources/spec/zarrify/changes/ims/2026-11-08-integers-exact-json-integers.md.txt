Changed 2026-11-08, with no change to the convention's own rules: the mirror's view shows an integer past
2^53 − 1 as a JSON integer, exact, where it was `{"$vz": "int", "v": digits}`
([conventions §8.7](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/conventions.md#87-the-view)), as the example of
[§5.1](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/zarrify/ims.md#51-the-ir-mirror) now shows. Every file's mirror changes (an HDF5 superblock's
undefined address is such an integer).
