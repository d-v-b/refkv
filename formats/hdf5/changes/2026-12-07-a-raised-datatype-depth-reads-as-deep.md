Changed 2026-12-07: with `hdf5.max_datatype_depth` raised far past its default, a file whose
datatypes nest as deep as the raised limit lets them reads as deep
([§8.3](../spec.md#83-checks)): its description, hierarchy and output are written, a compound's
data type, fill value and attribute values nested as deep as its datatype. No output within the
defaults changes.
