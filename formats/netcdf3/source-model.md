# netCDF3's source model

The elements of a netCDF3 source's IR, as refkv's parser builds them: internal, and no part of the
convention ([design/IR.md](../../design/IR.md)). The JSON Schema of the parser's IR is
`rust/refkv-core/src/formats/netcdf3/schema.json`.

| path | kind | what |
|---|---|---|
| `header` | value, `bytes[n]` | the header, from byte 0 to the end of its variable list |
| `variables/<k>` | data | the values of the fixed-size variable at position `k` of the header, its form `{"recipe": [["src", 0, null]]}` |
| `records` | data | the records, from the first record variable's `begin` to the end of the last record or the file's end, whichever is first, when the file has a record variable and a record ([netcdf3 §7.3](../../formats/netcdf3/spec.md#73-records)) |
| `gaps/<offset>` | gap | bytes no element claims: the padding after the header and between variables |

The IR's leaves rebuild the file.
