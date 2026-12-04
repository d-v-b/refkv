# H5J's source model

The elements of an H5J source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/h5j/schema.json`.

The IR is the HDF5 file's IR ([HDF5's source model](../hdf5/source-model.md)), but that the contiguous data of each channel
whose bytes the MP4 profile reads as a file, zarrified or not, is not one `data` element: it is a
struct `data` of the same extent whose children are the elements of its MP4 file's IR
([MP4's source model](../mp4/source-model.md)) but that file's root, each extent moved `a` bytes on (`a` where the dataset's
bytes start). So the IR holds the MP4 file's boxes, and its samples are `data` elements,
`data/samples/<T>/<j>` under the dataset's object. A channel whose bytes don't read as an MP4 file
(its `unread`, [h5j §8.6](../../formats/h5j/spec.md#86-the-description), as the first four reasons of
[h5j §8.2](../../formats/h5j/spec.md#82-channels) are, not the fifth, refkv's
MP4 convention zarrifying none of its tracks) keeps its `data` element.
