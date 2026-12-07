Changed 2026-12-07: the source metadata decodes every chunk in full, within budgets a caller raises
([§5.1](../spec.md#51-decoded-chunks), [§7.2](../spec.md#72-rejection)): its LV levels within
`nd2.lv_depth`, as the profile's are; an XML variant's elements within `nd2.xml_depth` (100), a chunk whose document element is not a
`variant` without a `value` staying the file's bytes at any depth; and the
chunks' bytes but the profile's, with what their compressed LV records inflate to, within
`nd2.source_bytes` (2^26), which also bounds their records. Past one the input refuses naming it
(`budget: XML variant elements nested more than 100 deep (limit "nd2.xml_depth")`, `budget: the
source metadata's chunks take more than 67108864 bytes (limit "nd2.source_bytes")`), where such a
chunk had been left in the file's bytes, its levels held to 100 whatever `nd2.lv_depth` was; with
the budget raised it is decoded. A chunk of more than 65536 LV records and byte-array bytes is
decoded, where it had been left in the file's bytes, and the profile's chunks are decoded as the
profile decoded them and charged nothing. A compressed LV record whose zlib stream
does not inflate is charged the bytes it inflated to before it stopped, where it had been charged
1032 times its chunk's bytes.
