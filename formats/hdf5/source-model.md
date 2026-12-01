# HDF5's source model

The elements of an HDF5 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/hdf5/schema.json`.

The IR's elements are the IMS convention's ([IMS's source model, Elements](../ims/source-model.md#elements)): the superblock,
the objects in canonical order ([hdf5 §2.2](../../formats/hdf5/spec.md#22-paths)) and then those no
path reaches in ascending address order, and the global heap collections that attributes and
datasets of strings and records name. The walk
([hdf5 §8.2](../../formats/hdf5/spec.md#82-reading)) reaches every object; every dataset's storage
(its chunks and contiguous data) is described whatever the IR's room, `2^21 + floor(size / 8)`
elements, presented or not, and the other structures while it lasts, as the IMS walk's room
([IMS's source model, The walk](../ims/source-model.md#the-walk)). Every byte no element claims is a gap, the bytes before a
user block's superblock ([hdf5 §8.2](../../formats/hdf5/spec.md#82-reading)) among them: the IR's
leaves rebuild the file.

A store run ([hdf5 §8.6](../../formats/hdf5/spec.md#86-external-files)) describes the structures of
a file a link names in place, as for the named file.
