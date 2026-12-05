Changed 2026-12-05: a variable block size stream is read, where it was rejected. Where its frames
are not of one block size (every frame but the last holding the first frame's block size, and the
last no more), the array `samples` is unsharded, on the zarr-extensions `rectilinear` grid, a chunk
`samples/c/<q>/0` a frame (`<q>` its index), its codecs `refkv.stream` alone; the summary's `shardFrames` and
`shards` are null and it has no `joinRanges` ([§4.1](../spec.md#41-the-array),
[§8.2](../spec.md#82-shards), [§8.3](../spec.md#83-summary)). Where they are of one block size, it
is sharded as a fixed block size stream is. The profile rejects a frame whose blocking strategy is
not the first frame's (a fixed block size stream with a later variable frame now gets this message,
where it got "a variable block size … is not supported"), and, in a variable block size stream, one
whose coded number is not the block sizes of the frames before it summed; the checks that no frame
holds more samples than the first and that only the last holds fewer apply to fixed block size
streams only ([§8.1](../spec.md#81-the-stream)). The description gains `blocking_strategy`
([§8.4](../spec.md#84-the-description)). Every accepted fixed block size stream's output is
unchanged.
