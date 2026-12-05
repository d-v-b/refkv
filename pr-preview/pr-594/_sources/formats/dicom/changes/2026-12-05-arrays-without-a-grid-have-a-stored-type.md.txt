Changed 2026-12-05, giving arrays a type they lacked: an array's stored type no longer depends on its
grid ([stored-arrays.md](../stored-arrays.md)). JPEG 2000 frames of `YBR_FULL_422`, a lookup table
whose one-byte entries Explicit VR Big Endian swaps, and a Pixel Data in an item that has no grid
now have the type their samples are, where the item's Pixel Representation gives it.
