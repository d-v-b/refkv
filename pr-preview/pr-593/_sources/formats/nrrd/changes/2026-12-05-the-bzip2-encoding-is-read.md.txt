Changed 2026-12-05: the bzip2 encoding (`bzip2`, `bz2`) is read, where it was rejected. Its data is
one chunk of the whole array, a reference to the stream as with gzip, whose codecs end in
`numcodecs.bz2`, after `refkv.skip` for a `byte skip` above 0; the root's `encoding` is `"bzip2"`
([§3](../spec.md#3-data-types-and-encodings), [§4.2](../spec.md#42-compressed-encodings)). The
profile rejects a stream shorter than 10 bytes, or one whose first 10 bytes are not a bzip2 stream's
header and its first block's magic number ([§8.4](../spec.md#84-the-data)). Section 4.2 is now
"Compressed encodings", and the gzip encoding's chunk type `NrrdGzipChunk` is `NrrdStreamChunk`
([§8.5](../spec.md#85-chunks)).
