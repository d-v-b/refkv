# Independent implementations

Each directory holds a reader, writer and harness CLI that an agent built from
[the archive spec of revision 7](https://github.com/d-v-b/refkv/blob/history/vzip-spec-r7/SPEC.md) (format version 0; the current
spec, revision 12, is [spec/refkv.md](../../spec/refkv.md) and
[spec/bindings/vzip.md](../../spec/bindings/vzip.md)) and
[HARNESS.md](../vzip/HARNESS.md) alone. The agents had no access to the
reference implementation, the test vectors or each other's code. Each agent's
`SPEC_NOTES.md` lists the ambiguities it reported; notes from every round are
at the tags `history/vzip-round-r1` to `history/vzip-round-r7` ([design/HISTORY.md](../../design/HISTORY.md)).

The Rust one is no longer independent as a writer: its `write` command writes
with the archive writer of [rust/refkv-vzip](../../rust/refkv-vzip), the one the
`vzip convert` CLI uses (which writes Python's archives byte for byte), and its
reader decodes the messages with that crate's codec. Its reader was brought to
revisions 11 and 12, and the other two readers to revision 12's URI resolution
(below). The Python one, whose reader `tools/compare.py` uses as the strict reader of every
archive the zarrifiers write, was then brought to revision 12 for reading local archives, and its
writer to revision 11's end records (last section).

| dir | language | dependencies | HTTP | run |
|---|---|---|---|---|
| `rust/` | Rust | flate2, refkv-vzip (the writer and the messages; hand-written HTTP/1.1 client, JSON parser, URI and date code) | http | `cargo build --release`, then `./vzip` |
| `typescript/` | TypeScript (Node ≥ 23, type stripping) | none | http, https | `./vzip` |
| `python/` | Python 3.12 | standard library | http, https | `./vzip` (needs `uv`) |

**Against the revision-7 suite**, all three pass every check, including the
HTTP profile:
- 5120/5120 read queries;
- 11/11 write cases;
- 41/41 rejections;
- 19892/19892 cross-reads;
- 3136/3136 HTTP checks.

There is no divergence between them.

**Against revision 8** they fail only four rules that revision 8 added
because of their round-7 notes:
- a repeated `ETag` field is an error even on an unpinned read (all three);
- the `Content-Range` unit is case-insensitive (TypeScript);
- query files with lone-surrogate keys, or with numbers of 2^53 or more, are
  invalid (TypeScript and Python).

**Against revision 11** the TypeScript and Python ones are unchanged, and `just conformance` reports
what revision 11 changed in the ZIP binding
([spec/bindings/vzip.md §10.1](../../spec/bindings/vzip.md#101-structure) rule 7,
[§10.2](../../spec/bindings/vzip.md#102-zip64)), besides the four rules above:
- **Writing:** none of their 11 written archives is valid, because none has
  the zip64 end records; the reference reader refuses to open them, which
  costs each 8 cross-read queries and 2 HTTP checks.
- **Reading:** each fails 14 of the 5173 read queries: it opens the
  revision-8 archives without zip64 records (unpaged and paged) and the
  archive pinning a large DEFLATE entry, all of which must fail to open; it
  takes the directory from end-record fields of zero or garbage, which
  readers must ignore (3 cases); and it gives entry errors for the entries of
  4 GiB or more in `large_entries` (6 queries).
- They read every archive the revision-11 writers write without a large
  entry: the end record's all-ones fields send them to the zip64 record.

The Rust one now passes every check of the revision-11 suite: its reader
requires the zip64 end records and takes the directory from them alone, reads
entries of 4 GiB or more, refuses a pinned large DEFLATE entry and a repeated
`ETag` field, and its archives are the revision-11 writer's.

**Against revision 12**, which changed how a `url` source resolves
([spec/refkv.md §5](../../spec/refkv.md#5-source-table)), all three readers
were brought to it, each from the spec's text: their `remove_dot_segments`
removes a dot segment written with `%2E` as it does the plain one, and their
resolution writes `/.` before a path that would start with `//` with no
authority. They read the read description's sources 25
(`data/%2E%2E/data/blob.bin`) and 26 (`data/%2e/blob.bin`) as
`data/blob.bin`, and `just conformance` reports what it reported for
revision 11: the Rust one passes every read query, and the TypeScript and
Python ones fail the same 14 of the 5173. Their base URI is always the
`file:` URI of a local path, so the rule that a base URI be absolute never
applies to them.

**The Python one at revision 12.** Its reader
([vzip_impl/reader.py](python/vzip_impl/reader.py)) now requires the zip64 end records and takes
the central directory from them alone, ignoring the end record's counts, size and offset
([spec/bindings/vzip.md §10.2](../../spec/bindings/vzip.md#102-zip64)); reads entries of 4 GiB or
more and gives the entry errors of large DEFLATE and large reference entries
([§10.1](../../spec/bindings/vzip.md#101-structure) rule 7); refuses a page index pinning a large
DEFLATE entry ([§12.2](../../spec/bindings/vzip.md#122-lookup)); checks a range's `crc32c` and
refuses one on a literal range ([spec/refkv.md §4.2](../../spec/refkv.md#42-range),
[§6.3](../../spec/refkv.md#63-resolving-a-reference)); decodes the source table's `revision`; has the
limits of the reader policy's rules 4 to 6 ([§6.7](../../spec/refkv.md#67-reader-policy), documented
in [SPEC_NOTES.md](python/SPEC_NOTES.md)); refuses a response with a repeated `Content-Range`,
`ETag` or `Last-Modified` field; and its CLI refuses a query with a lone surrogate or a number of
2^53 or more (HARNESS.md). Its writer writes the zip64 end records and the recorded revision.
`just conformance` then reports it passing every check, as the Rust one does: 5173/5173 read
queries, 11/11 write cases, 45/45 rejections and 19892/19892 cross-reads. What it still does not
do is the reader policy's rules 1 to 3 and 7: it reads `file`, `http` and `https` sources from any
host, which the suite does not test and `tools/compare.py`, which resolves no source, never needs.

The TypeScript one's failures are the suite's known gaps
([conformance/vzip/known_gaps.json](../vzip/known_gaps.json)), which `just conformance` and the
nightly workflow fail on if one closes or another opens.
