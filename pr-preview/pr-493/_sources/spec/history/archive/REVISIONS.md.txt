# Spec revision log

Each entry records what changed in spec/archive.md (SPEC.md at the
repository's root until the repository was reorganized, and so named in the
entries below), and what exposed the problem. Snapshots of the spec given to
each round's implementers are beside this file (`SPEC.r<N>.md`), and the
rounds' notes in `design/conformance/archive/r<N>/`.

## Before round 1 (found while building the conformance kit)

| § | problem | fix | found by |
|---|---|---|---|
| 5.1/5.2 | An empty literal `data` was indistinguishable from "no data": the encoding rules say empty defaults are omitted | `Range.data` is `optional bytes` (explicit presence); encoders emit set optional fields even when empty | writing the model |
| 5.1 | Behaviour for a known field arriving with the wrong wire type was unspecified | Malformed; strings must be valid UTF-8 | writing the reference decoder |
| 5.2/8.2 | "Source shorter than offset+length is an error" was impossible to enforce for partial reads of external objects without extra I/O | Define "out of bounds"; MUST error only if a returned byte lies past the end, MAY error otherwise | writing the model |
| 8.1 | Was `start > end` on a missing key an error or "missing"? | Error, whether or not the key is present | writing the model |
| 7.2 | The lookup rule made `__vz__/sources` and `__vz__/index` (trailer records, in no page) look missing | Readers know both entries from the archive comment | conformance self-test of the reference implementation |

## Round 1 (spec r1 → r2)

**Result:** all three implementations (Rust, TypeScript, Python) passed every
graded check on their first attempt:
- 3570/3570 read queries;
- 6/6 valid write cases;
- 11/11 rejections;
- 14120/14120 cross-read queries.

The spec was implementable and interoperable for well-formed archives. The
divergence report found **11 queries** where they gave different answers, each
allowed by the spec. All three agents' notes put "conforming readers can
disagree" first. Revision 2 removes that latitude.

| § (r1) | problem | r2 fix | evidence |
|---|---|---|---|
| 3.1, 8.2 | "MAY reject" vs "MUST report"; errors "at open or later" | One error model: §8.4 defines five classes (archive, entry, payload, resolution, request), each with the operations it fails. §8.6 lists the writer violations readers need not detect. | All 3 notes ranked this #1. Divergence: truncated payload / wire-type mismatch / long varint failed at open in ref, per query in the others. |
| 5.2 | Out-of-bounds: "MUST if a returned byte is past the end, MAY otherwise" | Exact rule: a resolved read fails iff the source is shorter than the bytes needed (§8.3). | Divergence: `r/short` range(1,3) gave bytes from ref/ts/py and an error from rust. |
| 5.2, 6, 8 | Are parts outside the request, or zero-length parts, validated? | Payload errors (decode, source index, literal fields) apply to every get. Resolution errors only for ranges overlapping the window. Zero-length ranges are never resolved. | All 3 notes (TS #3, Py A3, Rust A7). |
| 3.1 rule 3 | Contradiction: no local extra field, but ZIP64 sizes need one | Entry sizes must be < 0xFFFFFFFF; local ZIP64 is never needed. | All 3 notes (the planted flaw was found by all three). |
| 3.1 | ZIP64 threshold ("does not fit") and which end-record fields get sentinels | ZIP64 iff a value is ≥ the all-ones value; only overflowing fields get sentinels; readers use the zip64 record whenever the locator is present. | All 3 notes. |
| 4.3 | 65531-byte payload limit ignores a co-resident ZIP64 block | The whole extra field must be ≤ 65535. | All 3 notes. |
| 4.3, 8.2 | Reference body: check it or not? | Readers never check it; raw view returns it as stored. | Divergence: body ≠ payload, open failed in rust/py, not in ts/ref. |
| 4.3 | DEFLATE reference entry: open error or per key? | Entry error. | Divergence: open failed in rust/ts/py, not in ref. |
| 3.4 | Non-vzip ZIP: reject, or read as all-bytes | Reject (archive error); also any magic other than `vzip/1`. | Divergence: ref read as bytes; rust/ts/py rejected. |
| 3.4 | Locating the EOCD with a binary comment (backward scan can hit `PK\5\6` inside it) | Fixed positions: size−60 (38-byte comment) or size−44 (22-byte). | Rust A9, TS #21. |
| 3.4 | Cross-check comment vs central directory? | Readers use the comment; mismatch is in §8.6 (unspecified). | TS #11. |
| 5.1 | uint32 overflow, field numbers 0 / > 2^29−1, 10-byte varints > 2^64−1, non-minimal varints, field order | The first three are malformed. Non-minimal varints and any field order are accepted. Encoders use minimal varints. | Divergence: `source = 2^32` was truncated by ref, rejected by others. |
| 6 | Empty `url`: open error or resolution error | Archive error at open. | Divergence: open failed in rust/ts/py, not in ref. |
| 6 | URL details: percent-encoding, strict vs non-strict resolution, symlinks in base, `file:` host/query/relative path | `url` is a percent-encoded URI reference with strict RFC 3986 §5.2.2 resolution. The base is the lexically-normalised absolute path, symlinks not resolved. `file:` must have an empty or `localhost` authority, an absolute path and no query; the fragment is ignored. Anything else is a resolution error. | All 3 notes. The relative `file:` path rule was found while writing r2 test vectors. |
| 6 | `key` source naming `__vz__/sources` / `__vz__/index` | Writer must reject; reader resolution error. | Py C1, TS #18. |
| 7 | Validating §7.1 needs the whole CD, which defeats the index | Lookup algorithm normative (§7.2); index/CD consistency in §8.6. | Rust B1, TS #13. |
| 7 | `__vz__/index` with a 22-byte comment; pinned rules (duplicates, hidden, format entries) | Archive error; pinned: bytes entries only, not format entries, no duplicates. | All 3 notes. |
| 7, 9 | Layout circularity (index before indexed entries) | `__vz__/index` MUST follow every entry it indexes. | Py B9. |
| 9 | "Informative except where marked", nothing marked | §9.1 normative requirements, §9.2 informative layout. | TS #24. |
| — | No security considerations | §10: `file:` access, keys are not paths, size bounds. | Rust B5. |
| HARNESS | missing `source` default; `compress` on references; mixed range forms; `page_size` 0; pre-existing output; JSON number range | All specified. | All 3 notes. |

## Round 2 (spec r2 → r3)

**Result:** all three fresh implementations passed every graded check:
- 3829/3829 read queries;
- 6/6 write cases;
- 18/18 rejections;
- 14984/14984 cross-read queries.

The divergence report was **empty**: on every tested query, all four
implementations gave the same answer (round 1: 11 divergences). The notes
moved from "readers may disagree" to the edges: corrupt containers, the base
URI string, the order of checks.

r3 also adds **source pins** (§6.1), from the study of icechunk's
`etag_checksum` / `last_updated_at_checksum` ([proposals/source-pins.md](../../../design/proposals/source-pins.md)).

| § (r2) | problem | r3 fix | evidence |
|---|---|---|---|
| 8.4 | "In a paged archive, a record's problems surface as entry errors" implied archive errors in unpaged ones, contradicting the entry-error row | A record's own problems are entry errors in every archive. §8.1 lists exactly what open checks. | Py #1 (rust and py both chose entry errors anyway) |
| 8.1, 8.4 | "Bad end records" / "malformed page index" undefined; §8.1 forbids unlisted open errors | Both enumerated: end-record checks, format bodies within the file, CD structure for unpaged; page index decode, contiguity, bounds, increasing `first_key`, pinned rules | All 3 notes |
| 8.4 | Corrupt DEFLATE, body past EOF, inflated-size mismatch had no class | New class: **body error** (get/raw fail; a `key` source naming it is a resolution error) | All 3 notes |
| 8.4 | Order of checks (hidden + entry error, hidden + `start > end`) | Normative order: request, hidden, lookup/entry, body, payload, ranges | Rust #6, TS #8 |
| 3.3 | Records with empty / non-UTF-8 names unclassified | Ignored: they name no key | All 3 notes |
| 3.3 | UTF-16 vs UTF-8 sort order; `TextDecoder` stripping a BOM | Keys are byte strings, with examples; conformance keys 😀 / ～ / U+FFFF / BOM | TS #7 (both pitfalls hit during implementation) |
| 3.4 | Fall back from the −60 probe to −44 when the magic is wrong? | No fallback. A note shows the −60 probe can't match a fake record in a valid archive. | Rust #7, TS (proof in its notes) |
| 3.2 | zip64 EOCD "version 1"; disk numbers, versions | Exact record size/version; readers ignore disk numbers, versions, times, attributes | Py, TS minor |
| 4.3 | Payload limit depended on where the entry lands (ZIP64 block) | Fixed limit of 65519 bytes | All 3 notes |
| 3.1, 9.1 | Rule 7 limits compressed size too; §9.1 listed only uncompressed | Both listed | Rust #9 |
| 6 | Base URI string (encoding, `file:///` vs `file:/`), `getcwd` vs `$PWD` | Exact construction: `getcwd`, lexical normalisation, `file://` + percent-encoding of everything except unreserved/sub-delims/`:@/` | Rust #3, Py #2, TS #1 |
| 6 | What is a valid URI reference (non-ASCII, `1a:b`, `%zz`); writers not required to validate | Exactly RFC 3986 `URI-reference`, ASCII only; writers must reject others | All 3 notes |
| 6 | `file:` edge cases: empty `?`, `%2F`, case of scheme/`localhost` | Specified | Rust #4 |
| 5.1 | Library-based implementations vs the strict rules (groups, uint32, UTF-8); reserved field 2; message merging | Notes added; field 2 is skipped; no singular message fields, so merging never applies | Py #4 |
| 7 | Pinned hidden entries: spec allowed, harness forbade | Allowed in both | Rust, TS |
| 8.4, 10 | A reader's memory bound had no class | Request error for a documented limit | TS #3 |
| HARNESS | Error class not reported; defaults; JSON types; `{}` range with no sources | Errors carry `class`, and the runner checks it; defaults and strict types specified | All 3 notes |

The round-2 implementations were also run against the r3 suite (in
`rounds/r2/results_vs_r3`); see the round 3 entry.

## Round 3 (spec r3 → r4)

**Result:** all three fresh implementations passed every graded check:
- 5031/5031 read queries;
- 9/9 write cases;
- 28/28 rejections;
- 19676/19676 cross-read queries.

The divergence report was empty again. That includes the new pins, and the
stale-source use case from the icechunk study.

**The round found a bug in the test kit, not the spec.** The Python agent
resolved `data/blob.bin?` (an empty query) to a URL that has a query, and so
reported a resolution error. That is what RFC 3986 §5.2.2 requires. The
reference implementation and the model both used Python's
`urllib.parse.urljoin`, which silently drops an empty query. The reference
now has its own RFC 3986 resolver, which passes all §5.4 examples, and the
model was fixed. The Rust and TypeScript agents had it right too.

The notes reached deep edge cases. Two were real defects:

| § (r3) | problem | r4 fix | evidence |
|---|---|---|---|
| 3.2 | **False zip64 locator.** "Use the zip64 record whenever a locator precedes the EOCD" misreads a valid unpaged archive whose last record's name contains `PK\x06\x07` at that position | Zip64 records are used iff an EOCD count/size/offset is all ones (APPNOTE's convention); otherwise the preceding bytes are not examined. All four values come from the zip64 record. | TS #1. Against r4, **all three r3 implementations reject the valid archive** (`crafted/false_zip64_locator_signature`). |
| 6 | **Encoded dot segments.** `%2E%2E` survives dot-segment removal and becomes `..` after decoding: path traversal | A decoded `.` or `..` segment is a resolution error | TS #9. Against r4, **all three r3 implementations follow the traversal** (`r/encoded_dotdot`). |
| 8.1, 8.4 | "Inflate cleanly" undefined (trailing bytes, truncation); corruption outside a small window | Defined: one complete stream filling the body exactly. DEFLATE bodies are always inflated in full. | All 3 notes. The r3 implementations already agreed. |
| 8.4 | STORED entry with csize ≠ usize; offset 0xFFFFFFFF without a ZIP64 block | Body error; entry error | Rust #4, TS #7/#8, Py #6 |
| 8.4 | A resource limit vs the check order | A limit may be reported at any step | All 3 notes |
| 8.2, 7.2 | `list`: records outside their page's range, pinned keys, class of a page failure, "cannot be parsed" | Specified (lookup semantics; entry error; parse definition) | All 3 notes |
| 5.2, 8.4 | A zero-length range with an out-of-bounds source: payload error? | Yes: payload checks cover every range | TS #6 |
| 6, 6.1 | `file:/x` (absent authority); `//` in the base path; strong ETag grammar; pre-epoch rounding | Absent authority accepted; empty segments removed; ETag = `DQUOTE *etagc DQUOTE`, ASCII; times round down | Rust #6/#9, Py #10, TS #9 |
| HARNESS | `null` members; malformed query objects | `null` only for `page_size`; a malformed query invalidates the file (exit non-zero) | TS #10, Py |

Before round 4, the r3 implementations were run against the r4 suite. They
failed exactly the two defect fixes above and nothing else, so every other r4
change made explicit what the implementations already did.

## Convergence

| round | spec | implementations passing everything | divergent queries | what the notes were about |
|---|---|---|---|---|
| 1 | r1 | 3/3 | 11 | "conforming readers can disagree"; one contradiction (planted) |
| 2 | r2 | 3/3 | 0 | edges of the error model, base URI, check order |
| 3 | r3 | 3/3 | 0 | deep edges; two real defects (zip64 locator, encoded dot segments) |
| 4 | r4 | 3/3 | 0 | internal consistency of the text; HTTP and ZIP64 corner cases |

## Round 4 (spec r4 → r4.1)

**Result:** all three fresh implementations passed every graded check:
- 5129/5129 read queries;
- 9/9 write cases;
- 32/32 rejections;
- 20000/20000 cross-read queries.

The divergence report was empty. All three got both r4 fixes right: they
reject encoded dot segments and ignore a false zip64 locator.

r4.1 is one editorial fix. §6.1 said "rounded down" in the pin table but
"truncated" in the `file:` column; these differ before 1970, and Python #1
and TypeScript #4 both noticed.

**Open issues** reported in round 4, deferred: none produced a divergence on
the tested surface.

- **Text consistency:**
  - §8.1 lists "offset 0xFFFFFFFF without a ZIP64 block" as an entry error,
    but the §8.4 table doesn't.
  - Does `classify` fail on entry errors outside §4.1 (method, bit 0)?
    All three said yes.
- **ZIP64 extra-block parsing:** field order when a size is also all ones,
  blocks that are too short, duplicate `0x0001` blocks.
- **`list` with a page index:** define a page's key range exactly as
  `[first_key_i, first_key_{i+1})`, and say whether hidden-only pages are
  read.
- **Empty strings:** forbid an empty `first_key` and an empty pinned `key`.
- **Body errors:**
  - Do they apply to `raw` of reference entries?
  - STORED body partly outside the file: is it checked against the window or
    the whole extent?
  - Format entries' uncompressed size is never checked.
- **Resource limits:** "may be reported at any step" makes the error class
  implementation-dependent. Limits should be kept out of conformance.
- **Writer rejections in §9.1:** add `offset + length` overflow, Concat size
  overflow, keys over 65535 bytes, and lone surrogates.
- **HTTP pins:** a 200 that ignores Range, `Content-Range: bytes …/*`, 416,
  and pin times not representable as an HTTP-date.
- **HARNESS:**
  - `null` in unknown members;
  - a negative `modified_not_after` vs "all numbers are non-negative";
  - `compress: false` on reference entries.
- **Test-kit gap:** no HTTP cases. The reference reader had a
  double-percent-encoding bug for `http(s)` URLs that only showed up against a
  real server (see FINDINGS.md, "Real data").


## Revision 5: versioning and HTTP (requested)

Format version 0, specification revision 5.

**Versioning (§1.3).** vzip now has an integer **format version**, carried in
the archive's magic as `vzip/<N>`. This document specifies version **0**, so
the magic changes from `vzip/1` to `vzip/0` and the protobuf package from
`vzip.v1` to `vzip.v0`.

- **Revisions vs versions:** the document has revisions. A revision may
  clarify, resolve an ambiguity, fix a contradiction or add tests, but must
  not change the result of any operation that was already fully determined.
  Anything else is a new format version.
- **Why new fields mean a new version:** readers skip unknown protobuf
  fields, so a field added within a version (a new pin, say) would be
  silently ignored by older readers, and "fail closed" would become "fail
  open".
- **Readers** reject versions they don't implement, as an archive error.
- **Writers** should write the lowest version that can express the archive.
- **Version 0 is a draft:** until it is declared final, revisions may break
  the rule above, and this log says when they do. **Revision 5 does**: the
  magic changed.

**HTTP (§6.2).** Reading over HTTP is now specified:

- **Requests:** a GET with `Range` and `Accept-Encoding: identity`, and no
  HEAD or whole-object requests. Pins ride on those requests. Nearby ranges
  may be combined into one request.
- **Responses:** 206 with a total size; 206 with `*` (the size is unknown, so
  a `size` pin fails); 200 (the server ignored Range, so take the bytes from
  the body); 412 (a pin failed); 416 (the object is too short); any other
  status, or a non-identity `Content-Encoding` (resolution error).
- **Redirects and timestamps:** redirects may be followed, up to 5. A pin time
  that cannot be written as an HTTP-date is a resolution error.

**Round-4 open issues resolved:**
- the entry-error list now agrees between §8.1 and §8.4;
- ZIP64 extra-block parsing is specified (APPNOTE order; too short or
  duplicated → entry error);
- a page's key range is defined, along with which pages `list` reads;
- an empty `first_key` or pinned key makes the page index malformed;
- body errors apply to the whole extent of a body, and to `raw` of reference
  entries;
- format entries' uncompressed sizes are not checked;
- resource limits are kept out of conformance;
- §9.1 gains offset/size overflow and keys over 65535 bytes;
- readers ignore entry counts;
- URL syntax is checked at resolution;
- HARNESS: unknown members are ignored even if `null`, negative
  `modified_not_after` is allowed, and `compress: false` is allowed on
  references.

**Conformance kit:**
- **HTTP profile, optional, reported separately.**
  [`http_server.py`](../../../conformance/archive/http_server.py) is a local range server with strong
  ETags, Last-Modified, conditional requests, a request log and three quirk
  modes (`/norange/`, `/nototal/`, `/gzip/`). The `http_basic` and
  `http_paged` cases cover:
  - plain, percent-encoded and non-ASCII names, and a 404;
  - each pin passing and failing;
  - the quirks;
  - a clipped range and a 416.
- **Request accounting** checks, from the server's log:
  - at most one GET per resolved range, and none for `classify`;
  - no HEAD;
  - `Range` and `Accept-Encoding: identity` on every request;
  - `If-Match` and `If-Unmodified-Since` on pinned reads.
- **The HTTP cases immediately caught two bugs in the reference.** Its
  unpinned HTTP reads went through obstore, which rejects
  `Content-Range: …/*` and sends no `Accept-Encoding`. The reference now uses
  a small §6.2 reader for every `http(s)` read.
- `proto/vzip.proto` is now generated from the spec's Appendix A.

## Round 5 (spec r5 → r6)

**Result:** all three fresh implementations passed every graded check,
including the new HTTP profile:
- 5129/5129 read queries;
- 11/11 write cases;
- 32/32 rejections;
- 20000/20000 cross-reads;
- 1876/1876 HTTP checks, including request accounting.

The divergence report was empty.

**All three agents independently found the same design flaw in §6.2: pins
failed open.** The only failure signal for `etag` and `modified_not_after`
was a 412 response. A server or proxy that ignores conditional headers
answers 200 or 206, and the pin was never checked. The Python agent
demonstrated this against Python's stock `http.server`.

| § (r5) | problem | r6 fix | evidence |
|---|---|---|---|
| 6.2 | Pins fail open when a server ignores `If-Match`/`If-Unmodified-Since` | Readers check every successful response's `ETag` and `Last-Modified` against the pins; a missing or unparseable header is a resolution error | All 3 notes (Py #1, Rust #2, TS #3). Against r6, the r5 implementations fail exactly `h/nocond_bad_etag`, `h/nocond_bad_mtime` and `h/noetag_pinned`, and nothing else. |
| 6.2 | Redirects were "MAY follow": readers could disagree | MUST follow 301/302/303/307/308, up to 5; `Location` resolved per RFC 3986; `http(s)` only; headers re-sent; pins apply to the final response | TS #1, Py #2, Rust #7 |
| 3.4 | The note that the step-1 probe can't match a fake record "relies on disk numbers, which readers ignore" | The note now says it holds for valid (single-disk) archives, and that an invalid one is rejected, as intended | Py (built such a file) |

**Kit:** the HTTP server gained three quirk modes: `/nocond/` (ignores
conditional headers), `/noetag/` (no `ETag` or `Last-Modified`) and
`/redirect/N/`. There are seven new HTTP cases.

**A bug in the kit itself:** in the first run, `/noetag/` crashed the server
whenever a request carried `If-Match`, so `h/noetag_pinned` passed vacuously
for every reader. It was fixed before the results above.


**Open issues** from round 5, deferred:
- **HTTP response edge cases:**
  - a 206 without `Content-Range`, or with a multipart body;
  - a body whose length doesn't match its `Content-Range`;
  - chunked transfer encoding (all three implementations already treat the
    first two as resolution errors).
- **`list` on paged archives:** state the prefix-successor computation
  explicitly. Also, `classify` of an absent key whose page is broken: missing
  or entry error? (Rust chose entry error.)
- **ZIP64:** all-ones size fields in invalid archives.
- **"Lies within the file":** whether regions must also come before the end
  records.
- **`raw` of the format entries:** read through the comment or the CD record?
  All three use the comment.
- **§9.1:** whether writers must reject `key`/`data` source ranges past the
  end of a known value.
- **§5.1:** say explicitly that empty repeated message elements are emitted,
  and give the encoding of a negative `int64`.
- **§9.1:** the stated reason for putting the index last really only applies
  to pinned entries.
- **HARNESS:** whether `list` requires `prefix`; `range` on operations other
  than `get`; duplicate JSON members.

## Round 6 (spec r6)

**Result:** all three fresh implementations passed every graded check,
including the HTTP profile:
- 5129/5129 read queries;
- 11/11 write cases;
- 32/32 rejections;
- 20000/20000 cross-reads;
- 2506/2506 HTTP checks.

The divergence report was empty. All three implemented the r6 pin rules
correctly from the spec alone, without being told about the flaw: pins stay
closed when a server ignores conditional headers or sends no `ETag`, and
redirects are followed up to 5, `http(s)` only.

## Convergence (updated)

| round | spec | passing everything | divergent queries | what the notes were about |
|---|---|---|---|---|
| 1 | r1 | 3/3 | 11 | "conforming readers can disagree"; one contradiction (planted) |
| 2 | r2 | 3/3 | 0 | edges of the error model, base URI, check order |
| 3 | r3 | 3/3 | 0 | deep edges; two real defects (zip64 locator, encoded dot segments) |
| 4 | r4 | 3/3 | 0 | internal consistency; HTTP and ZIP64 corner cases |
| 5 | r5 + HTTP | 3/3 | 0 | one design flaw: pins failed open over HTTP |
| 6 | r6 + HTTP | 3/3 | 0 | details: HTTP-date formats, malformed 206s, `raw` of format entries |

**Open issues** from round 6, deferred. Several were raised by all three
agents, and none caused a divergence:

- **Format entries in the raw view.** Does `raw("__vz__/sources")` read through
  the comment or through the central directory record? All three chose the
  comment. Codify that.
- **What counts as a valid HTTP-date.** RFC 9110 requires accepting two
  obsolete formats. In one of them (RFC 850) a two-digit year is resolved
  against the reader's clock, so results can depend on when the reader runs.
  Rust and TypeScript flagged this as their #1 or #3 issue. Proposal: accept
  IMF-fixdate only, and treat anything else as uncheckable.
- **ZIP64 blocks.** How to read one when size fields are also all ones, and
  what to do with duplicate blocks when the offset isn't all ones.
- **Missing keys on a broken page.** A missing key whose page can't be parsed:
  `missing`, or an entry error? Rust chose entry error.
- **Paged `list`.** Give the exact interval test for which pages
  `list(prefix)` reads, with a worked example. All three asked for this.
- **Oversized payloads.** A payload between 65520 and 65531 bytes fits in the
  extra field but isn't classified; TypeScript accepts it.
- **Unhandled HTTP cases:**
  - a 206 whose body length or total is inconsistent, or which is multipart;
  - a redirect without a `Location` header;
  - a `Content-Encoding` list such as `identity, identity`;
  - URLs with userinfo or an empty host;
  - `localhost` with a port.
- **Literal ranges.** One with an explicitly encoded zero `source`: is that
  checked by value or by field presence? Python checks the value.
- **Empty `key` source.** An empty `url` is an open error, but an empty `key`
  isn't classified at open.
- **Memory.** Accepting a 200 response means downloading the whole object, so
  the limit needs guidance.
- **HARNESS:**
  - `get_raw` with a `range`;
  - unknown members inside queries;
  - `range: null`;
  - the overflow rejections, which the CLI's JSON number limit makes
    unreachable.

## Revision 7: the open issues from rounds 5 and 6

Format version 0, specification revision 7.

**§1.3 note: this revision breaks the revision rule.** Several of its choices
are ones none of the round-6 implementations used (listed below). That is
allowed only because version 0 is still a draft. After version 0 is final,
changes like these would need version 1.

| issue | r7 decision | already matched r6 implementations? |
|---|---|---|
| HTTP-date formats for `Last-Modified` (RFC 850 two-digit years depend on the reader's clock) | IMF-fixdate only, correct weekday; anything else → the pin can't be checked (resolution error) | **No**: all three accepted the obsolete formats (`h/oldate_pinned`) |
| 206 with no `Content-Range`, multipart, an inconsistent body length or total | resolution error | yes |
| Redirect without a `Location`, or with an invalid one | resolution error | yes |
| A `Content-Encoding` list such as `identity, identity` | resolution error (only an absent header or exactly `identity`) | TS yes; **Rust and Python no** |
| Chunked transfer coding | readers MUST accept it | yes |
| Userinfo or an empty host in `http(s)` URLs | resolution error | **No** (`h/userinfo`) |
| `file:` authority `localhost:80`, `user@localhost`, encoded `localhost` | not allowed: exactly `localhost` | (not tested) |
| ZIP64: a size field of 0xFFFFFFFF; duplicate `0x0001` blocks when the offset isn't all ones | entry errors | **No** |
| Payload of 65520–65531 bytes (fits the extra field, over the limit) | payload error | **No** |
| Empty `key` source | archive error at open, like an empty `url`; writers reject it | **No** |
| Missing key whose lookup page cannot be parsed | entry error | yes |
| Pages read by paged `list` | exact interval test, with a worked example | yes |
| `raw` of the format entries | through the comment; `raw("__vz__/index")` is missing in unpaged archives | yes (all chose the comment) |
| Literal range with an explicitly encoded zero `source` | checked by value: accepted | yes |
| `key`/`data` source range past the end of a value the writer knows | writers MUST reject | **No** (no writer checked) |
| "Lies within the file" | inside `[0, file size]`; overlaps aren't checked | yes |
| §5.1: empty repeated elements; negative `int64` | emitted (`0a 00`); 10-byte two's complement | yes |
| §9.1: reason for putting the index last | `__vz__/index` must follow the *pinned* entries; page offsets are relative to the CD | yes (editorial) |
| Memory for 200 responses | a documented limit → request error | (not tested) |
| HARNESS query rules | `range` only on `get`; `prefix` required; `range: null`, partial or negative ranges invalid; duplicate JSON members invalid; unknown members ignored | partly: TS accepted `range` on `get_raw`; Python accepted a negative range; **none** rejected duplicate members |

**Kit:**
- **Five new HTTP server modes:** `/oldate/`, `/multipart/`, `/badlen/`,
  `/nolocation/`, `/enclist/`. There are eight new HTTP cases, including a
  userinfo URL.
- **Seven new crafted cases:** all-ones size, duplicate ZIP64 block, a
  65520-byte payload, an explicit zero `source`, a missing key on a broken
  page, an empty `key` source, and reading a `data` range past the end. The
  last moved out of the basic description, because writers must now reject
  it.
- **Three new writer rejections and six new invalid query files.**
- **Each new HTTP case was checked to fail or pass for its intended reason.**
  This guards against the vacuous pass found in round 5.

**Result:** the reference passes everything:
- 5120/5120 read queries;
- 11/11 write cases;
- 41/41 rejections;
- 4973/4973 cross-reads;
- 1258/1258 HTTP checks.

The round-6 implementations, run against r7, fail exactly the rows marked
**No** above and nothing else.

## Round 7 (spec r7)

**Result:** all three fresh implementations passed every graded check:
- 5120/5120 read queries;
- 11/11 write cases;
- 41/41 rejections;
- 19892/19892 cross-reads;
- 3136/3136 HTTP checks.

The divergence report was empty. Every rule r7 newly chose was implemented
correctly from the text alone, including the ones the round-6
implementations had failed. Those are: IMF-fixdate-only, userinfo URLs,
`Content-Encoding` lists, ZIP64 size fields and duplicate blocks, oversized
payloads, empty `key` sources, the writer range checks, and the strict
harness query rules.

**Process note:** while deleting a temporary directory it had created one
level up, the TypeScript agent ran `ls` once on the parent scratchpad
directory. It read none of the files listed. File names don't reveal the
reference implementation or the test vectors, so the result stands.

| round | spec | passing everything | divergent queries | what the notes were about |
|---|---|---|---|---|
| 7 | r7 + HTTP | 3/3 | 0 | HTTP header-parsing minutiae; a few editorial gaps |

**Open issues** from round 7, deferred. None caused a divergence, and most
concern malformed HTTP responses or invalid archives:

- **§9.1:** does a zero-length range at an offset past the end of a `key` or
  `data` source "extend past the end"? Rust and TS reject it
  (`offset + length > len`).
- **§5.1:** when a non-repeated or `oneof` field appears twice, does an
  invalid *earlier* occurrence (uint32 overflow, bad UTF-8) make the message
  malformed? Rust: yes.
- **§6.2, header parsing:**
  - Does the `Content-Encoding` rule cover redirect, 412 and 416 responses?
  - Repeated `Content-Encoding`, `ETag`, `Last-Modified`, `Location` or
    `Content-Range` lines.
  - Case of the `bytes` unit, and whitespace.
  - Do the range and body-length checks apply to `bytes a-z/*` too? Python:
    yes.
  - A 200 shorter than the requested range.
  - A leap second (`:60`) in an IMF-fixdate.
- **§6.2, redirects:** how to count them ("a sixth is an error"), and whether
  the userinfo and empty-host rules apply to redirect targets.
- **URLs:** `http:/x` (no authority); empty or out-of-range ports.
- **§3.2:** a ZIP64 offset block longer than 8 bytes. All three use the
  first 8 bytes.
- **§8.1:** a resource limit hit while inflating a format entry at open. All
  three report an archive error. Say so.
- **§6:** base URI paths that aren't valid UTF-8, and `..` at the root.
- **§6.1:** a pin explicitly encoded as 0 still counts as a pin. Note it for
  protobuf-library implementations.
- **§8.1:** the same central-directory corruption is an archive error when
  unpaged but invisible when paged. This is by design; say so.
- **HARNESS:**
  - unknown members inside `range`;
  - a form member set to `null`;
  - non-string `key` or `prefix`;
  - numbers of 2^53 or more;
  - lone-surrogate strings;
  - an error class for internal bugs.

## Revision 8: version 0 becomes provisional

Format version 0, specification revision 8. **Status: provisional.**

§1.3 now defines three states for a format version:

- **draft:** anything may change.
- **provisional:** the format is believed complete, and implementers may
  rely on it. Revisions may still change it in response to outside feedback,
  but:
  - every change is logged here with its reason;
  - an incompatible change, meaning one that changes the result of an
    operation on an archive that was valid before, must be announced as
    incompatible, with the conformance suite updated;
  - incompatible changes are avoided whenever a compatible one would do.
- **final:** no incompatible change, ever. Changes of that kind become the
  next format version.

Version 0 becomes final once it has gone through outside review with no
incompatible change needed. Feedback is welcome as issues or pull requests.

**Revision 8 resolves the round-7 open issues:**

| issue | r8 decision | already matched r7 implementations? |
|---|---|---|
| Zero-length range at an offset past the end of a `key`/`data` source | "past the end" means `offset + length > size`, so writers reject it | yes (Rust, TS) |
| Invalid *earlier* occurrence of an overridden field | every occurrence must be valid. "Valid UTF-8" per RFC 3629. | yes: all three reject the corrected case |
| ZIP64 block longer than 8 bytes | the offset is the first 8 bytes; the rest is ignored | yes |
| Resource limit hit at open | archive error | yes |
| Paged vs unpaged corruption asymmetry | stated as intentional | (editorial) |
| A pin explicitly encoded as 0 | still a pin (presence); a note for protobuf-library users | (not tested) |
| `Content-Range` unit case | case-insensitive, one space (RFC 9110 §14.4) | **TS no** (required lowercase) |
| `bytes a-z/*` | same range and body-length checks as `/total` | yes |
| A 200 shorter than the requested range | resolution error | yes |
| Repeated `Content-Range`, `ETag`, `Last-Modified`, `Location` fields | resolution error | **No**: all three accepted a duplicate `ETag` on an unpinned read |
| Repeated `Content-Encoding` fields; which responses are checked | combined into one list; only the final 200/206 is checked | yes |
| Redirect counting | at most 5 redirects, so at most 6 requests; tested at exactly 5 (succeeds) and 6 (fails) | yes |
| URL rules on redirect targets; `http:/x`; ports | apply to every URL requested; an absent or empty host is an error; port > 65535 is an error; an empty port means the default | yes |
| Leap second; case of day and month names in IMF-fixdate | `:60` is accepted as the following second; names are case-sensitive | (not tested) |
| Base URI for non-UTF-8 paths; `..` at the root; `file:` path bytes | raw bytes are percent-encoded; `..` at the root is dropped; decoded bytes are used as they are | (not tested) |
| HARNESS: non-string or lone-surrogate `key`/`prefix`; numbers ≥ 2^53; unknown members in `range`; internal errors | malformed (exit non-zero); malformed; ignored; `class: "internal"`, always a failure | partly: **TS and Py** accepted lone surrogates and 2^53 |

**Kit:**
- **Five new HTTP server modes:** `/upperbytes/`, `/dupetag/`, `/dupenc/`,
  `/short200/`, `/redirectuser/`.
- **New HTTP cases:**
  - the exact redirect boundary: 5 redirects succeed, 6 fail;
  - a port above 65535.
- **Three new crafted cases:** a ZIP64 block longer than 8 bytes, and an
  invalid earlier occurrence in a payload and in the source table.
- **New rejections:** a zero-length range past the end, and three new
  malformed query files.

**Two bugs found in the kit itself while adding these:**
- **The redirect boundary.** The first version expected `/redirect/5/` to
  succeed, but that path makes 6 redirects (the `/redirect/0/` hop redirects
  too), and the reference correctly refused it. The cases now test 5 and 6
  exactly.
- **A crafted source table** had a wrong length byte. It failed for a
  different reason (a truncated field) than intended. Fixed and re-checked.

**Result:** the reference passes everything:
- 5125/5125 read queries;
- 11/11 write cases;
- 45/45 rejections;
- the whole HTTP profile.

Against r8, the round-7 implementations fail exactly the rows marked **No**
or partly above (`h/dupetag`, TS `h/upperbytes`, and two query-file
rejections), and nothing else.

## Revision 8.1: credit for prior work (editorial)

Format version 0, specification revision 8.1. **Status: provisional.**
Editorial only: no rule changes, so the revision 8 conformance suite applies
unchanged.

The new informative §1.4 credits the work vzip builds on:
- **kerchunk:** its reference specification defines vzip's data model. §1.4
  maps each kerchunk construct (inline data, `[url, offset, length]`,
  `base64:` values, `templates`) to its vzip counterpart.
- **VirtualiZarr:** its chunk manifests are what vzip references record, and
  the call for a Zarr-native on-disk manifest format (zarr-specs#287)
  motivated this work.
- **Icechunk:** its virtual chunk checks are the origin of source pins
  (§6.1).

PITCH.md gains a matching section, "Where the ideas come from".

## Revision 8.2: coalescing reads

Format version 0, specification revision 8.2. **Status: provisional.** No
result changes, so the revision 8 conformance suite applies unchanged.

**What prompted it.** Virtualizing Nikon ND2 files whose image rows are
padded (`widthBytes` larger than a row) gives one Concat per frame, with one
range per row. Every reader in this project fetched each range separately:
877 requests for one frame, which Zenodo answered with HTTP 429.

**The conflict.** §6.2 said a reader MAY combine reads of nearby ranges of
the same object into one request, but §8.3 said readers SHOULD fetch only
the bytes of the ranges, which a combined read with gaps does not.

**The change.**
- **§8.3:** readers SHOULD coalesce. Nearby reads of the same source become
  one read covering the gaps between them, and the gap bytes are never
  returned. "Nearby" is up to the reader; this project's readers use 64 KiB.
  The section also notes that coalescing cannot change a result: a combined
  read ends where one of its ranges ends, so it fails only where that range
  would.
- **§6.2:** the MAY becomes a SHOULD, pointing to §8.3.

**Implementations.** All three readers now coalesce: the reference reader
(`src/vzip/store.py`), the browser reader (`web/src/archive.ts`) and the
Neuroglancer driver (d-v-b/neuroglancer, `vzip` branch). An ND2 frame of 877
padded rows is now one request.

## Revision 9: reader policy, range checksums, recorded revision

Format version 0, specification revision 9. **Status: provisional.**
**Incompatible:** a reader following revision 9 refuses some reads that
revision 8 required it to make (rule 1 of the new §8.7), and archives
written under revision 9 carry fields that revision 8 readers skip. The
revision 8 conformance suite applies, with the harness policy that
HARNESS.md now states; the new rules have no cases yet.

**What prompted it.** An architecture review (ARCHITECTURE.md §2.4, §2.6,
§4) found that:
- readers resolved any scheme an archive named, with their own access: an
  archive on a web server could read `file:///etc/hosts` or a private
  bucket, and one value could fan out to about 10,000 requests. §10 only
  said SHOULD, and no reader did it;
- nothing detected a changed source unless the archive was pinned, the
  profiles wrote no pins, and pins cannot be checked across CORS, where a
  browser cannot see the headers;
- archives of different revisions of format version 0 could not be told
  apart.

**The changes.**
- **§8.7 (new): reader policy.** A `url` source, and every URL requested
  for it, is refused when its scheme differs from the archive's (`http`
  and `https` count as one) unless the application allows that scheme; an
  application may give a URL prefix list instead, which then decides alone.
  Readers have, and document, a maximum number of sources (archive error at
  open), a maximum number of reads per `get` after coalescing (request
  error, before any read), and a maximum inflated size of a format entry,
  enforced while inflating (archive error). An application may let a
  reader skip pins it cannot see (a browser, cross-origin). The defaults of
  the project's readers are in a table: no other schemes, no prefix list,
  2^22 sources, 1024 reads per `get`, 256 MiB, unverifiable pins fail.
- **§5.2: `Range.crc32c` (field 6).** An optional CRC-32C of a source
  range's bytes. A reader that needs any part of such a range reads it
  whole and checks it before returning anything (§8.3); a mismatch is a
  resolution error. A literal range with a checksum is malformed, and a
  writer rejects it (§9.1). It depends on no header, so it works where pins
  cannot be checked.
- **§6.1: pins.** Writers SHOULD pin `size` on every `url` source whose
  size they know, and `etag` when they saw a strong tag; the one exception
  to "pins fail closed" is §8.7 rule 6.
- **§1.3, §6: the recorded revision, and the release rule.**
  `SourceTable.revision` (field 2) records the revision a writer followed
  (9 here); readers never reject on it. Until the first release archives are
  version 0; at release the text becomes version 1, tagged `vzip-format-v1`,
  and every later breaking change increments the version and is tagged
  `vzip-format-v<N>`.
- **§10** points to §8.7, and says what it does not cover: hosts on a
  private network reached over the archive's own scheme, for which an
  application should give a prefix list.

**Implementations.** The reference reader (`src/vzip/store.py`) and the
browser reader (`web/src/archive.ts`) implement the policy, the limits and
the checksum, and both writers write the revision and accept checksums. The
virtualizers (VIRTUALIZE.md revision 19) now pin `size`, and `etag` where
they saw one, and record checksums when asked to. The independent
implementations in `impls/` predate the revision.

## Revision 10: secure defaults for schemes, hosts and proxies

Format version 0, specification revision 10. **Status: provisional.**
**Incompatible:** with the default policy, a reader following revision 10
makes some reads that revision 9 refused (a local archive's `http` and
`https` sources on public hosts) and refuses some that it made (requests to
loopback, private, link-local and other special addresses from any
archive, and requests through a proxy). The revision 8 conformance suite
applies; its archives' HTTP sources are on `127.0.0.1`, so the runner
gives each reader the option that allows private hosts (HARNESS.md). The
new rules have no cases yet.

**What prompted it.** The project's principle for the reader policy is that
the default is secure, and that every unsafe behavior is an explicit
opt-out whose name says it is unsafe. Revision 9's rule 1 was symmetric:
it kept a remote archive from local files, but also kept a local archive
from the web, which every local archive of web sources had to opt out of
(the harness, the CLI and every verify script passed a "web and files"
policy). And §10 conceded that any archive could reach any host on the
reader's private network, or a cloud metadata address, over `http`.

**The changes.**
- **§8.7 rule 1 (schemes)** is asymmetric: every archive may read `http`
  and `https`; only a local archive may read `file`; every other scheme
  needs the application's permission. Allowing `file` for a remote archive
  is a separate setting, named as unsafe, not one of the allowed schemes.
- **§8.7 rule 3 (hosts, new):** IP addresses fall into the classes
  loopback, private, link-local, special and public (a table of ranges;
  IPv6 forms that embed IPv4 take the IPv4 address's class). A request,
  redirects included, may go to a non-public address only if the
  application allows private hosts, a setting named as unsafe. No archive
  is an exception, local ones and ones on a private host included. The
  check applies to the address the request is sent to: readers that
  resolve names connect only to an address they checked, and check a
  reused connection's peer. A request through a proxy cannot be checked,
  so it is refused unless the application allows unchecked proxies, a
  second unsafe setting that the error names; the reader then checks what
  the name resolves to locally. Readers that cannot see addresses
  (browsers) check IP literals and `localhost` in the URL, and rely on
  Private Network Access for the rest. A prefix list does not lift the
  rule.
- **§8.7 rules 3–6** become rules 4–7.
- **§8.7's table of defaults** gains the scheme, host and proxy defaults
  and the names of the unsafe settings in the project's readers.
- **§10** says what the policy now covers, and what it does not: public
  hosts, readers that cannot see addresses, and the unsafe settings.

**Implementations.** The reference reader (`src/vzip/policy.py`,
`src/vzip/store.py`) resolves each host itself, checks every address, and
connects to the checked address, keeping the host name for `Host` and TLS;
it checks the peer of a kept-alive connection before reusing it, and
refuses the proxies that urllib would use (`http_proxy`, `https_proxy`, the
system's settings, less `no_proxy`; `all_proxy` is not used). Its unsafe
settings are `allow_files_from_remote_archives`, `allow_private_hosts` and
`allow_unchecked_proxy`; its CLI takes `--allow-private-hosts`. The
TypeScript reader (`web/src/archive.ts`) has `allowFilesFromRemoteArchives`,
`allowPrivateHosts` and `allowUncheckedProxy`. In a browser it checks hosts
as written; under Node, `#net` (`web/src/net_node.ts`) checks the addresses
it connects to as the Python reader does, follows redirects itself, and
refuses the proxy that `NODE_USE_ENV_PROXY` would use. `WEB_AND_FILES` is
gone; the verify scripts, the comparison benchmark and the tests whose
servers are on `127.0.0.1` allow private hosts by name. Both writers record
revision 10.

The harness itself had two failures that came from this branch's earlier
work, not from the revision: the model expected `__vz__/sources` without
the recorded revision (`conformance/model.py` now takes it from the
archive, since the value is the writer's), and the
`url_not_a_uri_reference` case added sources through a writer internal
that the bulk url-source path had replaced (`conformance/cases.py` now uses
`VZipWriter.source`).

## Revision 10.1: reference values, and the ZIP binding (structure only)

Format version 0, specification revision 10.1. **Status: provisional.**
**No requirement changed:** every revision 10 archive is valid under 10.1,
every reader gives the same result on it, and the revision 8 conformance
suite applies unchanged, with the same results. Only the structure of the
document changed. The revision 10 text is kept as
[SPEC.r10.md](SPEC.r10.md).

**Amended (informative only).** [§4.5](../../archive.md#45-where-bytes-that-no-source-holds-go-informative)
was added after the restructure: it says when a reference's bytes that no
source holds belong in a literal range, a `data` source or a `key` source,
and why. No requirement changed.

**What prompted it.** The document described vzip as "a ZIP container for
byte-range references". The user asked to frame it as ZIP plus a reference
value type: any storage backend that can tell a bytes value from a
reference value can hold a virtual store, and ZIP is one such backend. The
text mixed the two throughout, for example in §8 "Reading", which held both
the operations and the central directory.

**The changes.**
- **Two parts.** [Part 1](../../archive.md#part-1-reference-values) is the
  reference value type, with no ZIP terms: the data model, the messages, the
  source table and its pins, reading over HTTP, the operations, resolution,
  the error classes and their order, the reader policy, the writer's checks,
  and the security considerations that do not depend on ZIP.
  [Part 2](../../archive.md#part-2-the-zip-binding) is the ZIP binding: the
  container, ZIP64, file names, classification by the 0x7A76 and 0x7A77
  extra fields, the entry rules, the archive comment and magic, the hidden
  entries, the page index, and the parts of opening, listing, the raw view,
  the errors, writing and security that depend on ZIP.
- **Bindings** ([§3](../../archive.md#3-bindings)). A binding defines
  exactly three things: how a value is marked as a reference; where and how
  the store's source table is stored, with any auxiliary data of its own;
  and how keys map to the backend's names, including the names it reserves
  for itself. An informative section sketches object stores, file systems,
  databases and HTTP as backends, and what a binding for them would have to
  settle (the source table's atomicity, listing, the base URI, names,
  recognition, payload size, errors).
- **The core has no reserved prefix.** A store is a plain mapping, and has
  exactly one source table, which is not a value of the mapping. The
  `__vz__/` prefix, hidden keys and the format entries are the ZIP
  binding's ([§11.4](../../archive.md#114-hidden-entries)), with the same
  rules as before: hidden keys are missing for classify and get, are not
  listed, are visible in the raw view, and may be named by a `key` source;
  a `key` source naming a format entry is a resolution error, and a writer
  rejects it.
- **Errors.** The six classes, their effects and their order are in Part 1
  ([§6.4](../../archive.md#64-errors)); their names are unchanged, since
  readers report them. The ZIP binding lists its causes of archive, entry,
  body and payload errors ([§13.3](../../archive.md#133-errors)).
- **Writing** and **security** are split the same way
  ([§7](../../archive.md#7-writing) and
  [§14.1](../../archive.md#141-requirements);
  [§8](../../archive.md#8-security-considerations) and
  [§15](../../archive.md#15-security-considerations-for-zip)). §8.7 rule 6
  (now [§6.7](../../archive.md#67-reader-policy) rule 6) bounds the data
  read at open; in a vzip archive that is the format entries, as before.
- **Section numbers.** Every section moved. Old to new: §1 stays; §2 → §2;
  §3 → §10; §4 → §11; §5 → §4; §6 → §5; §7 → §12; §8.1 → §6.1 and §13.1;
  §8.2 → §6.2 and §13.2; §8.3 → §6.3; §8.4 → §6.4 and §13.3; §8.5 → §6.5;
  §8.6 → §6.6 and §13.4; §8.7 → §6.7; §9.1 → §7 and §14.1; §9.2 → §14.2;
  §10 → §8 and §15. Every link in the repository was updated.

**The recorded revision stays 10.** Archives record the whole number of
the revision their writer followed ([§1.3](../../archive.md#13-versioning)), so writers still write 10, and
archive bytes do not change. A revision that changes no result is a point
revision, as 8.1 and 8.2 were.

## Revision 11: ZIP64 end records in every archive, and large entries

Format version 0, specification revision 11. **Status: provisional.**
**Incompatible:** an archive without the zip64 end records, which every
archive written under revision 10.1 or earlier with fewer than 65,535
entries and a central directory below 4 GiB is, no longer opens: it is an
archive error. To convert one, replace its end of central directory record
with a zip64 end record, a locator and an all-ones end record; nothing
before the end of the central directory changes. The rest of the revision
is compatible: every other archive valid under 10.1 is still valid, with the
same results. The revision 10.1 text is kept as [SPEC.r10.1.md](SPEC.r10.1.md),
and its harness as [HARNESS.r10.1.md](HARNESS.r10.1.md).

**Numbering.** These changes were first written, on the branch of
[PR #5](https://github.com/d-v-b/vzip/pull/5), as revisions 9, 10 and 10.1
of the text before the split into two parts. `main` then used those numbers
for other changes (the reader policy, private hosts, and the split), so the
branch was rebuilt on revision 10.1 and its three revisions became this one.
Its former numbering is superseded:

| PR #5's revision | what it changed | here |
|---|---|---|
| 9 | the zip64 end records in every archive; large entries | [§10.1](../../archive.md#101-structure) rules 4 and 7, [§10.2](../../archive.md#102-zip64), [§10.4](../../archive.md#104-end-of-central-directory-record-and-archive-comment), [§11.3](../../archive.md#113-reference-entries), [§13.1](../../archive.md#131-opening), [§13.3](../../archive.md#133-errors), [§13.4](../../archive.md#134-violations-readers-need-not-detect), [§14.1](../../archive.md#141-requirements), [§14.2](../../archive.md#142-recommended-layout-informative) |
| 10 (merged into it from PR #18) | related ZIP profiles; local headers that belong to no entry; file names | [§9.1](../../archive.md#91-related-zip-profiles-informative), [§10.1](../../archive.md#101-structure) rule 2, [§14.3](../../archive.md#143-archive-file-names) |
| 10.1 | a pinned large entry must be STORED, and what rule 7 implies, stated in full | [§12.2](../../archive.md#122-lookup), [§10.2](../../archive.md#102-zip64), [§13.4](../../archive.md#134-violations-readers-need-not-detect), [§14.1](../../archive.md#141-requirements) |

Every change is in Part 2, the ZIP binding. Part 1 does not change; the
introduction's [§1.3](../../archive.md#13-versioning) gains a paragraph
announcing the incompatible change.

### The end records

**What prompted it.** Outside review
([issue 4](https://github.com/d-v-b/vzip/issues/4)) proposed making ZIP64
unconditional, and asked whether "exactly where a value is too large, and
nowhere else" (r10.1 §10.2) was a deliberate trade-off. It was not: it was
the default carried over from revision 1. The part of the proposal that
concerns the end records ("option A") is adopted, for these reasons:

- **The conditional rule had a path that small archives never took.** An
  archive that crossed 65,535 entries, or a central directory offset or size
  of 4 GiB, changed shape at its tail. The suite exercised the entry-count
  threshold with one 70,000-entry archive and never the other two.
- **It had already produced a defect.** Round 3's rule ("use the zip64
  record whenever a locator precedes the end record") misread a valid
  archive whose last file name contained a locator signature, and all three
  round-3 implementations rejected it. Revision 4 fixed that with a second
  conditional rule. With the locator always present, the bytes before the
  end record are never file-name bytes, and both rules go away.
- **It costs 76 bytes per archive** and nothing per entry.

| § | r10.1 | r11 |
|---|---|---|
| [10.2](../../archive.md#102-zip64), writers | zip64 end record and locator if and only if a count, size or offset is too large; only the overflowing end-record fields are all ones | zip64 end record and locator in every archive, directly after the central directory; the end record's two counts, size and offset are all ones in every archive |
| [10.2](../../archive.md#102-zip64), readers | use the zip64 record if and only if an end-record count, size or offset is all ones; otherwise do not examine the bytes before the end record | always take the directory's size and offset from the zip64 record; a missing locator is an archive error; the end record's counts, size and offset are ignored, whatever they hold |
| [10.4](../../archive.md#104-end-of-central-directory-record-and-archive-comment) | step 1 cannot match a fake record because the real record's disk number is 0 | the same argument, restated for a tail that now ends in a locator |
| [13.1](../../archive.md#131-opening) | "the zip64 records are used when, and only when, §10.2 says so" | the locator and the record it names are checked in every archive |
| [13.4](../../archive.md#134-violations-readers-need-not-detect) | readers need not detect ZIP64 used where not needed | the same for a record's ZIP64 block, for end-record fields that are not all ones, and for a zip64 record that is not adjacent to the directory and the locator |
| [14.2](../../archive.md#142-recommended-layout-informative) | zip64 end records "if needed" | always |

**Decisions:**

- **End-record fields are all ones, not the actual values.** A generic ZIP
  reader is then sent to the zip64 record, so it reads the same four values
  a vzip reader does, and the writer has no threshold left at the tail.
- **Readers ignore those fields rather than requiring all ones.** An archive
  with other values there is invalid
  ([§13.4](../../archive.md#134-violations-readers-need-not-detect)) but
  reads normally.
- **Central directory records keep a conditional ZIP64 block.** A record
  carries one only when a value does not fit its field (its local header
  offset, or, for a large entry, its sizes). A block on every record
  ("option B") would add 12 bytes to each record, about 16% of the central
  directory of a per-chunk archive, and remove no reader rule.
- **The magic stays `vzip/0`.** [§1.3](../../archive.md#13-versioning)
  allows an incompatible change to a provisional version if this changelog
  announces it and the suite is updated.

### Large entries

Revision 10.1 limited every entry to less than 4 GiB, so that sizes never
needed ZIP64 and no local header had an extra field. A Zarr shard can be
4 GiB or more, and a vzip archive holding shards as bytes entries could not
store it. The limit is lifted with the standard ZIP64 layout, applied only
to the entries that need it:

| § | r10.1 | r11 |
|---|---|---|
| [10.1](../../archive.md#101-structure) rule 4 | every local header has an empty extra field | the same, except that a large entry's has exactly the 20-byte ZIP64 field (sizes only); its body offset is 20 bytes further on |
| [10.1](../../archive.md#101-structure) rule 7 | sizes are less than 0xFFFFFFFF | an entry of 0xFFFFFFFF bytes or more (compressed or not) is **large**: both size fields are all ones in both headers, and the sizes are in the ZIP64 field. A large entry MUST be STORED (method 8 is an entry error), and the format entries are never large |
| [10.2](../../archive.md#102-zip64) | a record's ZIP64 block holds only the offset; a size field of 0xFFFFFFFF is an entry error | the block holds the sizes of a large entry, then an offset that needs it, in APPNOTE order, and both sizes or neither; exactly one all-ones size field, a block too short for what the record needs, or two blocks are entry errors |
| [11.3](../../archive.md#113-reference-entries) | — | a large reference entry is an entry error (payloads are at most 65,519 bytes, so it is never needed) |
| [12.2](../../archive.md#122-lookup) | a pinned `method` other than 0 or 8 is malformed | also malformed: a pinned entry whose `size` or `csize` is 0xFFFFFFFF or more with a `method` other than 0 |
| [13.3](../../archive.md#133-errors) | — | a large entry with method 8, and a large reference entry, are entry errors |
| [13.4](../../archive.md#134-violations-readers-need-not-detect) | rule 7 violations go undetected | except a large entry with method 8, and a large reference entry |
| [14.1](../../archive.md#141-requirements) | writers reject a bytes entry of 0xFFFFFFFF bytes or more | writers reject a large entry that would use method 8, and a source table or page index of 0xFFFFFFFF bytes or more |

**Decisions:**

- **The body offset still comes from the central directory record alone.**
  Whether an entry is large is decided by its two size fields, and the local
  extra field's length is then fixed (20 bytes), so a reader never reads a
  local header to find a body.
- **It costs nothing for entries under 4 GiB.** A ZIP64 field in every local
  header ("option C" in issue 4) would cost 20 bytes per entry, which in a
  per-chunk archive is mostly reference entries that can never be large.
- **Large entries are STORED.** A DEFLATE body is inflated in full even for
  a small window ([§13.3](../../archive.md#133-errors)), which for an entry
  of 4 GiB or more defeats range reads;
  [issue 15](https://github.com/d-v-b/vzip/issues/15) points out this is the
  cost SOZip exists to remove. Shards are compressed inside, and OME-Zarr
  RFC 9 asks for ZIP-level compression to be off, so nothing is lost.
- **Pinned large entries are checked in the page index.** A large entry with
  method 8 is detected from its central directory record, but a pinned key
  never has its record consulted
  ([§12.2](../../archive.md#122-lookup)): its sizes and method come from the
  `Pinned` message. Without the new check, a page index pinning a large
  DEFLATE entry opened cleanly, and `get` inflated the whole body, which
  rule 7 exists to prevent. (PR #5 found this gap in its own text, as its
  revision 10.1.)
- **It is what ZIP64 tools expect.** APPNOTE requires the local ZIP64 field
  when the local size fields are all ones; tools that read local headers
  (and `unzip -t`, which checks them) find the sizes where they look for
  them.

The reference writer gains `VZipWriter.add_file`, which streams a file into
a STORED entry (one pass for the CRC-32, one to copy), so a shard of any
size is never held in memory.

**Checked by hand (PR #5) on the large-entry crafted archive** (8 GiB,
sparse): Python's `zipfile` reads every size, offset and body; `bsdtar -tv`
lists every size. macOS's UnZip 6.00 reads the large entries but reports
"extra field (type: 0x0001) corrupt" for the entry whose central directory
record follows the large ones and holds only an offset in its ZIP64 block,
and fails to find its local header; the bytes are as APPNOTE describes, and
the same layout would come from any ZIP64 writer. UnZip appears to carry
state over from the previous entry when it decodes a ZIP64 block.

### Related ZIP profiles, and local headers outside the directory

Outside review compared vzip with OME-Zarr RFC 9
([issue 16](https://github.com/d-v-b/vzip/issues/16),
[issue 13](https://github.com/d-v-b/vzip/issues/13)) and SOZip
([issue 15](https://github.com/d-v-b/vzip/issues/15)), and proposed a
fixed-record-length index ([issue 14](https://github.com/d-v-b/vzip/issues/14)).
Large entries take two of their points (RFC 9 item 5 and SOZip point 3: entries
of 4 GiB or more; SOZip point 1: large entries are STORED). This revision
takes the rest that need no new format rule. None of it changes a reader
result.

| § | r10.1 | r11 |
|---|---|---|
| [9.1](../../archive.md#91-related-zip-profiles-informative) | — | new, informative: vzip does not aim to produce `.ozx` files, and an `.ozx` file is one of the objects a vzip archive can refer to; vzip does not support SOZip |
| [10.1](../../archive.md#101-structure) rule 2 | "every entry has exactly one local file header", silent on local headers that belong to no entry | a writer MUST NOT write a local header that no central directory record points to (SOZip's index files are such headers); readers never look for one. Bytes that belong to no entry MAY lie between entries (padding), but MUST NOT contain a local file header signature |
| [14.3](../../archive.md#143-archive-file-names) | — | new: archives SHOULD be named `.vzip`; an archive with reference entries SHOULD NOT be named `.ozx` |

**Why rule 2 forbids them.** Rule 2 could be read either way, and issue 15
asked for a position. vzip readers find entries only through the central
directory ([§10.1](../../archive.md#101-structure) rule 4), so a header
outside it is invisible to them, and allowing it would buy nothing but SOZip
indexes, which vzip readers would not use: a DEFLATE body is inflated in
full, and a large entry is STORED. Forbidding it keeps "the archive is its
central directory" literally true. The rule is a writer requirement that
readers need not detect
([§13.4](../../archive.md#134-violations-readers-need-not-detect)), which is
why it changes no reader result.

**Why padding between entries is allowed.** Rule 2 forbids headers outside
the central directory, not bytes. A writer may pad so that bodies start at
aligned offsets, which lets readers map or read chunks directly from
storage; vzip cannot align with a local extra field, as zipalign does,
because rule 4 keeps that field empty. The cost is that ZIP tools which read
local headers in sequence (Java's `ZipInputStream`, streaming unzippers)
cannot read a padded archive. That trade raises the ceiling for readers that
go through the central directory, which every vzip reader does, and the
writers in this repository don't pad. Padding MUST NOT contain the local
file header signature, so that no tool that scans for headers can mistake it
for an entry.

**Not adopted, and why:**

- **A JSON archive comment (issue 13), and `.ozx` compatibility in general
  (issue 16).** Decided in
  [the author's reply to issue 16](https://github.com/d-v-b/vzip/issues/16):
  compatibility with `.ozx` is not a goal. An archive with reference entries
  is not readable by an RFC 9 reader whatever its comment says, which is
  decisive; an archive without them is close to zipped Zarr already. And
  RFC 9 only restricts zipped Zarr, adding no meaning to entries, so there
  is nothing for vzip to combine with it. Instead, an `.ozx` file is one of
  the objects a vzip archive can refer to.
- **A fixed-record-length index (issue 14).** Positional access (cursors,
  parallel listing, sampling) is not among vzip's current operations. The
  page index is variable-length and downloaded whole, so its size grows with
  the number of entries; if that becomes a problem, the per-group form of
  the issue's variant B is the likely direction, as a new hidden entry.
- **SOZip support (issue 15, options a and b).** Large inline DEFLATE
  entries are out of scope (option c).
- **ZIP64 fields on every record (issue 4, options B and C).** See the end
  records and large entries above.

### Compatibility

| archive | reader | result |
|---|---|---|
| revision 10.1 or earlier, without zip64 end records | revision 11 | archive error |
| revision 10.1 or earlier, with zip64 end records but end-record fields that are not all ones | revision 11 | read normally (those fields are ignored); the archive is not valid ([§13.4](../../archive.md#134-violations-readers-need-not-detect)) |
| revision 11, no large entries | the three round-7 implementations | read normally: the all-ones fields send them to the zip64 record |
| revision 11, large entries | the three round-7 implementations | entry error for the large entries; the rest reads normally |
| revision 11 | a reader following the revision-10.1 text strictly | archive error: r10.1 §13.1 uses the zip64 records "when, and only when" §10.2 needs them, which it does not for a small archive |
| revision 11 | a ZIP tool that supports ZIP64 | read normally (but see UnZip 6.00 above) |

A tool without ZIP64 support cannot read a vzip archive any more.

### Kit

- **The validator** (`conformance/archive/validate.py`) requires the zip64
  record directly after the central directory and the locator directly after
  it, a size field of 44, "version needed" 45, single-disk fields, and an
  all-ones end record. For a large entry it requires the 20-byte local ZIP64
  field, all-ones size fields in both headers and method 0, and on every
  other entry an empty local extra field and equal local sizes. It checks
  that the first entry starts at offset 0, that entries overlap neither each
  other nor the central directory, and that bytes between entries hold no
  local file header signature (rule 2); padding itself is allowed.
- **Retired crafted cases:** `false_zip64_locator_signature` and
  `zip64_sentinel_without_locator`, which tested the two conditional rules.
  `end_record_signatures_in_name` keeps the part of the first that still
  applies.
- **New crafted cases that must fail to open:** no zip64 records
  (`zip64_end_records_missing`); a revision-10.1 archive, unpaged and paged
  (`revision_8_archive_without_zip64_records`, `…_paged`); a locator that
  does not immediately precede the end record; a zip64 record with a wrong
  signature, with a size field of 45, or outside the file; a central
  directory outside the file; a pinned large DEFLATE entry
  (`pinned_large_deflate`).
- **New crafted cases that must read normally:** end-record fields of zero,
  of garbage (unpaged and paged), and of the actual values; wrong entry
  counts in the zip64 record; a last file name full of end-record
  signatures; a SOZip-style local header that no record points to
  (`local_header_without_record`).
- **Large entries:** `large_entries` holds an entry of exactly 0xFFFFFFFF
  bytes, one of 2^32 + 3, and entries after them past 8 GiB, read by range
  from a sparse file. Entry errors: a ZIP64 block too short for the sizes,
  one holding the sizes but not the offset, no block at all, a large
  reference entry, and a large entry with method 8.
- **HARNESS.md** names revision 11 and says how the large-entry archive is
  written.

### Implementations

- **Python** (`python/src/vzip/archive.py`, `store.py`): the writer writes
  the end records always, and writes a large entry's local and central ZIP64
  fields; `add_file` streams a file into a STORED entry; it refuses to
  DEFLATE an entry of 4 GiB or more. The reader requires the locator and the
  zip64 record, decodes a large entry's sizes and offset, and gives the new
  entry errors; the page index check refuses a pinned large DEFLATE entry.
  `SPEC_REVISION` is 11.
- **TypeScript** (`js/src/writer.ts`, `archive.ts`): the same, with the
  headers and end records written by exported functions (`localHeader`,
  `centralRecord`, `endRecords`) that the tests check directly. This writer
  holds the archive in memory and writes no page index, so it has no
  `add_file`. `SPEC_REVISION` is 11.
- **Tests** in `python/tests/test_archive.py` and `js/test/zip64.test.ts`:
  one test of the valid combinations of each rule, and one per error case.
  The Python reader reads entries past 8 GiB from a sparse file; the
  TypeScript reader, which holds archives in memory, is checked on patched
  central directory records instead.
- **The independent implementations** in `conformance/impls/` are frozen at
  revision 7 and were not changed (PR #5 had patched them; that patch was
  not carried over). They read every archive the revision-11 writers write
  without a large entry. They fail what revision 11 changed, which
  [conformance/impls/README.md](../../../conformance/impls/README.md) lists:
  their written archives have no zip64 end records (0/11 valid, so the
  reference cannot cross-read them), and each fails 14 read queries (three
  archives that must fail to open, three whose end-record fields must be
  ignored, and the six queries of `large_entries` on large entries).

**Result** (`conformance/archive/run.py`, reference and the three frozen
implementations):

| impl | read queries | write cases valid | rejects | cross-reads | HTTP profile |
|---|---|---|---|---|---|
| reference, r10.1 | 5125/5125 (72 archives) | 11/11 | 45/45 | 19892/19892 | 3906/3946 |
| reference, r11 | 5173/5173 (92 archives) | 11/11 | 45/45 | 19892/19892 | 3906/3946 |
| Rust, r11 | 5159/5173 | 0/11 | 45/45 | 19884/19892 | 3894/3946 |
| TypeScript, r11 | 5159/5173 | 0/11 | 43/45 | 19884/19892 | 3884/3946 |
| Python, r11 | 5159/5173 | 0/11 | 43/45 | 19884/19892 | 3894/3946 |

The HTTP failures, and the TypeScript and Python rejections, are the
revision-8 rules the round-7 implementations never implemented, as on
revision 10.1. Every archive the reference writer writes grows by exactly 76
bytes (the zip64 record and locator); its source table, which records
revision 11 instead of 10, also deflates one byte shorter in most of the
kit's archives. The 70,000-entry archive, which had the records already,
does not change size.

## Revision 11.1: `file:` URIs on Windows

Format version 0, specification revision 11.1. **Status: provisional.** No
result changes on POSIX, so the revision 11 conformance suite applies
unchanged; stores still record revision 11.

**What prompted it.** [§5](../../refkv.md#5-source-table) built a store's
base URI from a POSIX path and mapped `file:` URIs back to POSIX paths, and
said only that "other systems follow RFC 8089". On Windows the reference
implementation wrote `file://C:%5C...` for `C:\...`, and then read `C:` as an
authority and refused it, so it could not read an archive it had written.

**The change.**
- **[§5](../../refkv.md#5-source-table):** the Windows mapping, from
  [RFC 8089 Appendix E](https://www.rfc-editor.org/rfc/rfc8089#appendix-E).
  `C:\data\x.vzip` is `file:///C:/data/x.vzip`; a UNC path
  `\\server\share\x` is `file://server/share/x`. Mapping back, the path
  must be UTF-8, hold no `\` (as from `%5C`, which would be a separator), and
  start with a drive letter; `file:///data/x`, which would depend on the
  current drive, is a resolution error.
- **UNC paths are refused by default.** A host in a `file:` URL is a UNC
  server, which a reader reaches over the network, and to which Windows may
  send the user's credentials. A reader refuses it unless the application
  allows **file hosts**, an unsafe setting of its own; an archive opened
  from a UNC path still reads itself. This keeps the rule of revision 2 that
  a `file:` URI's authority is empty or `localhost` for every reader that
  does not opt in.
- **[§6.7](../../refkv.md#67-reader-policy) rule 1:** a `file:` URL with a host
  is refused whatever the scheme setting or a prefix list allows, unless
  file hosts are allowed.

**Implementations.** The reference implementation
(`python/src/refkv/uri.py`) follows it, with the path flavor (posixpath or
ntpath) as a parameter, so its tests check the Windows mapping on every
system; `Policy(allow_file_hosts=True)` is the setting. Its URIs for POSIX
paths are unchanged, byte for byte. The browser reader reads only `http(s)`
sources, and is unchanged.

## Revision 11.2: the host rule for the store's own requests

Format version 0, specification revision 11.2. **Status: provisional.** No
result changes for a reader that does not take up the new permission, so the
revision 11 conformance suite applies unchanged (its archives are local
files); stores still record revision 11.

**What prompted it.** The reference Python reader read an archive at an
`http(s)` URL with obstore, whose HTTP client makes its own connections, so
rule 3 of [§6.7](../../refkv.md#67-reader-policy) could not be applied to the
archive's requests or their redirects. The reader now reads the archive with
its own HTTP client, the one that reads sources, and checks those requests as
it checks a source's. [§6.1](../../refkv.md#61-opening) forbade an error at
open that it does not list, and rule 3 said that the store's own location is
not checked, so the check needed the specification's leave.

**The change.**
- **[§6.7](../../refkv.md#67-reader-policy) rule 3:** the store's own location
  is still the application's choice, and a reader need not check it. A
  reader MAY apply the rule to the store's own requests, under the same
  setting: the location's host, and every address and redirect target those
  requests reach. A store's location can come from an untrusted place, and a
  public host can redirect a request for it to a private address.
- **[§6.1](../../refkv.md#61-opening):** a refusal of the store's own requests
  by a reader that applies the rule is an archive error.
- **[§8](../../refkv.md#8-security-considerations):** the store's own requests
  are among what the policy does not cover, for a reader that does not
  apply rule 3 to them.
- **The defaults table:** the Python reader applies the rule to a store it
  reads over HTTP.

**Implementations.** The reference implementation reads an archive at an
`http(s)` URL with `refkv.reader.HttpObjects`, over the HTTP client that
reads sources: an archive on a loopback, private, link-local or special
address, or one redirected to such an address, is refused unless
`Policy(allow_private_hosts=True)`. The browser reader is unchanged: it does
not check the archive's location.

## Revision 11.3: the perfect-hash binding's place (editorial)

Format version 0, specification revision 11.3. **Status: provisional.** No
result changes for any store, so the revision 11 conformance suite applies
unchanged; stores still record revision 11.

**What prompted it.** The perfect-hash binding was added on 2026-10-24
(d-v-b/refkv#79) as Part 3, a draft, in
[spec/bindings/phkv.md](../../bindings/phkv.md), under the unchanged revision
11.2 and with no entry here. Part 1 still said in places that the
specification has one binding and one format version, and Part 2 that its
introduction covers "both parts". A documentation audit on 2026-11-01 found
the gap.

**The change.**
- **This entry** records Part 3's addition, under revision 11.2, on
  2026-10-24: the phkv container (a superblock, a section directory, a
  perfect hash of the keys, records), standalone or inside a vzip archive
  (the hybrid profile), its sections numbered from
  [§16](../../bindings/phkv.md#16-what-the-phkv-binding-defines).
- **[§1](../../refkv.md#1-introduction):** the parts share the introduction
  and the revision; Parts 1 and 2 share the format version, and Part 3 is
  outside its promise.
- **[§1.2](../../refkv.md#12-conformance):** the specification defines two
  bindings, ZIP, normative and tested, and the perfect-hash binding, a draft
  no conformance suite tests yet.
- **[§1.3](../../refkv.md#13-versioning):** what Part 3's provisional format
  version 0 promises: nothing yet. Any revision may change what a phkv store of
  version 0 is, without a new version, until Part 3 leaves draft; a change to
  Part 3 is not a change to the format of Parts 1 and 2, nor to the format
  version a vzip archive records.
- **Part 2's introduction** says that it shares the format version with Part 1,
  and that Part 3 shares only the revisions; **Part 3's** version line says
  that its version is a draft's.

**Relation to the split plan.** The plan in d-v-b/refkv#150
(`design/plans/split-bindings.md`) makes phkv a specification of its own, with
its own format version, revisions and numbering, and drops the hybrid profile.
When it lands, its step 3 replaces the passages above: refkv.md then lists
Parts 1 and 2 alone. Until then, this revision states Part 3's status as it is.

## Open feedback: browser readers (from the Neuroglancer driver)

The Neuroglancer driver
([`src/kvstore/vzip/`](https://github.com/d-v-b/neuroglancer/tree/vzip/src/kvstore/vzip)
in the fork d-v-b/neuroglancer) is the first
reader to run inside a web browser. Its demo reads the IDR OME-TIFF from
`ftp.ebi.ac.uk`, and that turned up §6.2 rules a browser cannot follow:

- **`Accept-Encoding` cannot be set.** It is a forbidden request header.
  Browsers send `identity` for range requests on their own, and the driver
  still rejects encoded responses.
- **Redirects are not under the reader's control.** `fetch` follows up to 20
  redirects itself, so the 5-redirect limit cannot be enforced.
- **Headers are hidden cross-origin.** `ETag`, `Last-Modified` and
  `Content-Range` are visible only if the server lists them in
  `Access-Control-Expose-Headers`. `If-Match` and `If-Unmodified-Since` also
  need the server to allow them in the CORS preflight. EBI allows `Range`,
  but none of these.
  - **Pins** therefore cannot be checked against such a server, and pinned
    reads fail closed. The demo uses an archive written without pins.
  - **Every 206 response** lacks a visible `Content-Range`, so §6.2 as written
    rejects all reads. The driver accepts a cross-origin 206 with no visible
    `Content-Range` if the body has exactly the requested length. The size is
    then unknown, so a `size` pin fails.

A future revision could define a "browser profile" that permits these
relaxations explicitly. It could also say what a writer can do to keep pins
checkable in browsers, such as recommending servers that expose the headers.

## Revision 11.4: a range of an object stored with a content coding

Format version 0, specification revision 11.4. **Status: provisional.** No store's values change.
An object store serves an object uploaded with a `Content-Encoding` with that header on every
response, and a range of the stored bytes, and the rule of
[§5.2](../../refkv.md#52-reading-over-http) made every such object unreadable, whatever the store's
pins said. The chunks of Harris15, a Neuroglancer precomputed volume, are stored that way, with
`Content-Encoding: br`
([the precomputed convention §6.3](../../zarrify/precomputed.md#63-content-codings)). A reader MAY
now accept a 206 whose `Content-Range` total equals the source's `size` pin. A compressing proxy,
which the rule is there to catch, changes the total or sends no range, and a source without a `size`
pin is refused as before. A reader that refuses every such response still conforms, so the
conformance suite and its three implementations are unchanged.

## Revision 11.5: reads shared between values

Format version 0, specification revision 11.5. **Status: provisional.** No store's values change.
A client such as zarr-python asks for each chunk with a `get` of its own, so
[§6.3](../../refkv.md#63-resolving-a-reference) coalescing, which spoke of one `get`, left a plane of
1024 one-row strips at 1024 requests. A reader MAY now combine the reads of `get`s in progress at the
same time. The section's rule that coalescing changes no result needed spelling out for them, since a
shared read can fail where only one of its reads would: the reader then makes each read on its own.
[§6.7](../../refkv.md#67-reader-policy) rule 5 still counts the reads of one `get` by itself. A reader
that combines nothing across `get`s still conforms, so the conformance suite and its three
implementations are unchanged.

## Revision 11.6: the bytes of one value, and how much shared reads amplify

Format version 0, specification revision 11.6. **Status: provisional.** No store's values change.
[§6.7](../../refkv.md#67-reader-policy) rule 5 bounded the reads of one `get` and nothing else, so a
store of a few bytes could name a range of terabytes, or a data source of 256 MiB thousands of
times, and a reader would fetch or build all of it. A reader MUST now also have a maximum number of
bytes one `get` takes, which bounds both the bytes it fetches (its coalesced reads with the bytes
between their ranges, and once a `get` a `key` source's value the reader holds whole to read it)
and the bytes it builds its value from (the bytes of each range it resolves, each time, a range with
a `crc32c` whole), refused as a request error before any source is read, but for looking up the
entry a `key` source names: 2^31 in the Python and
TypeScript readers of the specification's repository, 2^32 in its Rust phkv reader. The
conformance suite's three implementations bound a `get`'s window and an entry's inflated body at
1 GiB, but bound neither the reads nor the bytes a `get` takes, so they do not meet rule 5; the
suite does not test it. Coalescing
([§6.3](../../refkv.md#63-resolving-a-reference)) MUST NOT take a `get` past that bound: the reader
combines fewer reads instead, and the readers here close the narrowest gaps first, within a
**coalescing gap** their policy sets (64 KiB by default; 0 combines only reads that touch). How many
bytes the reads of different `get`s fetch to save requests, 4 times what they ask for plus that gap,
is a setting of the policy too, its read amplification; a shared read never joins a read to a run
within the coalescing gap of a read of the same `get` in it, unless it touches or overlaps the run,
since those are reads that `get`'s own coalescing could have combined and kept apart; nor makes a request of more than
the bytes per `get` but for a read longer than that, a request of its own. A `key` source's value that
the reader holds whole to read a range of it counts as fetched once a `get`, the bytes the reader
reads to hold it, whether or not it already holds the value, and each range cut from it is built
from each time; which values those are is each reader's.
Rule 5 also says what a writer does with these limits: nothing. They are each reader's, which a
reader of a trusted store may raise, so a writer does not hold a store to them; refkv's writers no
longer refuse a value of more than 1024 reads. The limits are implementation-defined, as rule 5's
were, and the suite's cases are unchanged.

## Revision 11.7: a store reads no local file unless the application allows it

Format version 0, specification revision 11.7. **Status: provisional.** No store's values change, but
a reader that followed revision 11.6 by default no longer conforms. [§6.7](../../refkv.md#67-reader-policy)
rule 1 let a store opened from a local path read any `file` source. A store's location says nothing of
who wrote it, so a service that downloaded a store and opened it by path gave that store its local files
to read and return, as [an HDF5 file's external storage did in an incident the HDF Group
described](https://www.hdfgroup.org/2026/07/31/when-an-hdf5-file-points-outside-itself/). `file` is now
a scheme like any other, refused for every store unless the application allows it, and a `file:` prefix
(rule 2) also binds the file's path with symbolic links followed, checked at each read for the file
opened against the prefix's path as resolved once, when the prefix was given. The separate setting that let a remote store read every file is gone. A store a zarrifier has
just built may still read the files it found, as if its prefixes were their directory and the URLs of
its other sources, and a writer
does not refuse a `file` source. The conformance
runner allows `file` for the reference reader; the three implementations, which were built
from revision 7 and have no policy, are unchanged.

## Revision 11.8: the schema split by part (editorial)

Format version 0, specification revision 11.8. **Status: provisional.** No
result changes for any store, and no message's encoding changes, so the
revision 11 conformance suite applies unchanged; stores still record revision
11.

**What prompted it.** [Appendix A](../../refkv.md#appendix-a-complete-schema),
the schema of Part 1, also held `CdIndex`, the ZIP binding's page index
([§12](../../bindings/vzip.md#12-page-index-optional)), with a note that only
that binding used it, and spec/proto/refkv.proto copied the appendix. A
reader of Part 1, or the author of another binding, met a message that no
store of theirs could hold.

**The change.**
- **[Appendix A](../../refkv.md#appendix-a-complete-schema)** holds the
  messages every store uses, whatever its binding: `Range`, `Concat`,
  `Source` and `SourceTable`, in the package `refkv.v0`, as
  spec/proto/refkv.proto.
- **[§12](../../bindings/vzip.md#12-page-index-optional)** gives `CdIndex` in
  a package of its own, `refkv.vzip.v0`, as spec/proto/vzip.proto. A
  package name is not encoded, so every page index decodes as before.
- **spec/tools/test_proto.py** checks that each file under spec/proto/ is its
  section's schema block, and that no message is in both. Until now the
  file's header said it was generated from the appendix, but nothing
  generated or checked it.
- **The kit's descriptors** (conformance/vzip/pbref.py) build the two files
  and packages the same way.

## Revision 11.9: a `file:` prefix in another spelling

Format version 0, specification revision 11.9. **Status: provisional.** No
store's values change, and every reader that conformed to revision 11.8
still does, so the revision 11 conformance suite applies unchanged; stores
still record revision 11.

**What prompted it.** [§6.7](../../refkv.md#67-reader-policy) rule 2
compares a URL with a prefix as strings, and resolution spells a local
path's URI with `(`, `)` and the other sub-delims as they are
([§5](../../refkv.md#5-source-table)). Python's `Path.as_uri()`, which the
docs used to write a directory's prefix, percent-encodes them, so a prefix
for a directory named `a (b)` matched none of its files. A review of the
TIFF stack example found it.

**The change.** Rule 2 lets a reader also match a `file:` prefix in the
spelling resolution gives its path. The comparison is still exact, against
that spelling, and the prefix's real path still binds the file read. refkv's
Python reader does this: `refkv.Policy` matches a `file:` prefix as given and
in `refkv.uri.file_uri`'s spelling.

## Revision 12: references resolve as the strict RFC 3986 libraries resolve them

Format version 0, specification revision 12. **Status: provisional.**
**Incompatible:** a `url` source that names its object through a dot
segment written with `%2E`, which was a resolution error, now reads the
object the segment leads to, and a source resolved against a base URI that
is not an absolute URI, which resolved, is now a resolution error. Every
other result of a store valid under 11.9 is the same. Stores record
revision 12.

**What prompted it.** refkv's three hosts each carried their own copy of
RFC 3986's grammar and §5.2 resolution (Python and JavaScript regular
expressions, and Rust), and none was a library's. A comparison of the Rust
copy with the maintained crates `iri-string` and `fluent-uri`, over 550,460
pairs of base and reference
([#476](https://github.com/d-v-b/refkv/pull/476)), found that they agreed
everywhere except where refkv's text or its copies were wrong:

- **IP literals.** The copies accepted any unreserved or sub-delim
  characters between `[` and `]` (`//[hello]`, `//[1::2::3]`), though
  [§5](../../refkv.md#5-source-table) already required RFC 3986's grammar,
  whose IP literal is an IPv6 address or an IPvFuture. The libraries were
  right; no text changes for this.
- **Encoded dot segments.** RFC 3986 §5.2.4 removes `.` and `..` as written;
  `%2E` is the same character (§2.3), and the libraries, like the WHATWG URL
  Standard, remove `%2E%2E` as `..`. A browser's `fetch` does so in any
  case, so a browser reader could not keep the encoded segment that the
  text kept.
- **`//` with no authority.** §5.2's algorithm turns `foo:/` and `.//b` into
  `foo://b`, which parses back with `b` as its host. The libraries and the
  WHATWG URL Standard write `foo:/.//b`.
- **The base URI.** RFC 3986 §5.1 requires an absolute URI; refkv resolved
  against any string.

**The change.** [§5](../../refkv.md#5-source-table) states the two rules
that close the gaps (encoded dot segments, and `/.` before `//`), requires
the base URI to be an absolute URI without its fragment, and says why the
`file:` rule against encoded dot segments remains (a store's own location,
which nothing resolves). [§5.2](../../refkv.md#52-reading-over-http)
resolves a redirect's `Location` as a `url` source.
[§1.3](../../refkv.md#13-versioning) announces the incompatible change.
refkv's hosts take validation and resolution from `iri-string`, through the
Rust core: the CLI directly, Python through the core's host rules, and the
browser code through refkv-uri's own wasm32 module.

**Conformance.** The suite tests revision 12: cases 25 (`data/%2E%2E/data/blob.bin`)
and 26 (`data/%2e/blob.bin`) of the read description now read
`data/blob.bin`, where they were errors.
