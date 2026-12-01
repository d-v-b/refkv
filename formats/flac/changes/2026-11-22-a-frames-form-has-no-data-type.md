Changed 2026-11-22: a frame's form gives no data type in its geometry, only its block size and
channels ([§5.3](https://github.com/d-v-b/refkv/blob/afd729b0ee2c7e4ca79bcad00c9df31f0bcb52e5/spec/zarrify/flac.md#53-elements)): its codec's `bits_per_sample` gives the samples'
width, and refkv's plan decides the output's data type, as it did. The IR mirror of every file
changes; no other output does.
