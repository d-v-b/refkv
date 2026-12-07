Changed 2026-12-07: with `hdf5.max_datatype_depth` raised far past its default, a file whose
datatypes nest as deep as the raised limit reads as deep ([§8.3](../spec.md#83-checks)), alone
or with the files it links ([§8.6](../spec.md#86-external-files)): its description, hierarchy
and output are written, with a compound's data type, fill value and attribute values nested as
deep as its datatype. No output within the
defaults changes.
