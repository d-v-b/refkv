Changed 2026-12-05: one rule says which arrays have a stored type, for every format alike
([§2.6](../../stored-array.md#26-the-stored-type)): whether an array has a grid does not matter,
and `source` gives one only where its profile says what its encodings decode to. `item_bits` is
given wherever the source declares the elements' size ([§2](../../stored-array.md#2-the-description)),
and the check refuses a stored type where a codec of the array's chains makes elements of no type
the IR knows ([§5.1](../../stored-array.md#51-each-description)).
