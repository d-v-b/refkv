# FLAC: stored arrays

What the FLAC parser describes as stored arrays ([stored-array.md](../../spec/stored-array.md)), part of [the FLAC profile](spec.md).

A FLAC file's samples are one stored array,
keyed by its STREAMINFO block, the value `metadata/0/streaminfo`, with no index. The parser's
description gives the key: its `elements` has that element's id as `streaminfo`
([flac.md §8.4](spec.md#84-the-description)).

- **Declarations.** One: the STREAMINFO block, whose fields give the sample rate, the channels,
  the bit depth, the samples in all and the MD5 of the decoded samples.
- **`shape`** is the samples, then the channels: the frames' samples in all, which the parser
  checks are STREAMINFO's total where it records one, 0 meaning unknown
  ([flac.md §8.1](spec.md#81-the-stream)), and STREAMINFO's channels. A sample's channels are together, last, as the codec makes them.
- **`item_bits`** is the bit depth rounded up to whole bytes: 8, 16, 24 or 32. These are the bytes
  STREAMINFO's MD5 is of (RFC 9639 §8.2): each sample little-endian, sign-extended.
- **The grid** is the frames, then `Each` of the channels, under `short`: along time `Each` of the
  first frame's block size where the frames are of one block size
  ([flac.md §4.1](spec.md#41-the-array): every frame but the last holds it and the last no more;
  every fixed block size stream, and a variable one whose frames are so), and otherwise the list of the frames' block sizes, each run of two or
  more equal ones `[n, c]` ([stored-array.md §2.3](../../spec/stored-array.md#23-the-grid)): a
  variable block size stream whose frames are not of one block size. Each frame is a
  row, the element `frames/<j>`, whole.
- **The chain** is one, `flac`, its `setup` the STREAMINFO block. A frame decodes alone: FLAC has
  no state from frame to frame, so the codec is not a stream ([stored-array.md §3.1](../../spec/stored-array.md#31-chains)).
- **The grid** is dense: FLAC has no fill value.
