# Zarrification harness

For [spec/zarrify.md](../../spec/zarrify.md) and its profiles, each
`<p>/spec.md` under [formats/](../../formats/) (version 0, draft). This
document says how an implementation is run and checked. It adds no rules to
the specification.

## The command

An implementation is a command:

```
zarrify <url> <out.json>
```

- `<url>` is an `http://` URL of a file of any file profile (an image, audio, a
  table or a model's tensors, a SAFE zip included), or of a store of any store profile, whose URL
  ends in `/` ([§1.4](../../spec/zarrify.md#14-store-inputs)). A file read as a store is read with
  the files beside it, by name ([§1.8](../../spec/zarrify.md#18-files-read-as-stores) lists them).
  Use the URL, exactly as given, as the input URL `U` of the specification
  ([§1.2](../../spec/zarrify.md#12-input)).
- On success, write the output ([§1.1](../../spec/zarrify.md#11-output-and-equivalence)) to `<out.json>` as described below, and
  exit with status 0. Printing a one-line summary to stdout is optional.
- If the specification rejects the input, exit with status 3, write nothing,
  and print the reason to stderr.
- If reading fails (a network error, or a response other than those below),
  exit with any other status (for example 1). Any status other than 0 and 3
  means the implementation failed.

## Reading the input

The harness serves every input over plain HTTP/1.1 (no TLS) from a local
server that:

- answers `HEAD` with `Content-Length` (the file's size);
- answers `GET` with a single `Range: bytes=a-b` header with 206 and
  `Content-Range: bytes a-b/size`;
- refuses `GET` without `Range` (403).

Read only the file's structure (headers, directories, metadata), never its
pixel data. Files can be tens of gigabytes. Caching reads in blocks is
recommended.

A store is listed as [§1.5](../../spec/zarrify.md#15-listing-a-store) says. Store URLs from the harness are path-style
(`http://127.0.0.1:<port>/f/...` and `http://127.0.0.1:<port>/u/...`, with
the buckets `f` and `u`), and the server answers
`GET /<bucket>/?list-type=2&prefix=<P>[&continuation-token=<T>]` with an S3
`ListBucketResult` of at most 100 keys per page. A store's objects are served
like files (`HEAD`, and `GET` with a single `Range`), at the store URL
followed by the key ([§1.4](../../spec/zarrify.md#14-store-inputs)).

A store may also be listed the Hugging Face Hub's way
([§1.5](../../spec/zarrify.md#15-listing-a-store)). The server is a Hub endpoint at
`http://127.0.0.1:<port>/hub/`, which [`compare.py`](../../tools/compare.py) passes to the implementations it runs
as `HF_ENDPOINT`. There the model repository `f/fixtures` is the fixture directory, so
`http://127.0.0.1:<port>/hub/f/fixtures/tree/main/<format>/<store name>/` is a fixture
store. Any other repository is the Hub's own, read through the server's cache. A tree page
holds at most 16 entries, directories among them, and links the next page with a `Link`
header whose URL is relative. `compare.py` lists each store profile's largest fixture store
that it does not reject this way too (`fixture-hub-<store name>`).

## The output file

A JSON object:

```json
{
  "sources": ["<url>", {"data": "/9j/2wBDAA..."}],
  "entries": {
    "0/c/0/0/0": {"ranges": [[0, 4096, 1000]]},
    "0/zarr.json": {"json": {"zarr_format": 3, "...": "..."}},
    "OME/METADATA.ome.xml": {"base64": "PE9NRS..."}
  }
}
```

- `sources`: the source table, in order. A `url` source is its URL, a
  string; a `data` source is `{"data": "<base64>"}`. A file's table is
  `<url>`, then its data sources if its profile has any ([§1.2](../../spec/zarrify.md#12-input)); a store's is
  one URL per chunk entry, in key order ([§1.4](../../spec/zarrify.md#14-store-inputs)).
- `entries`: one member per key. The value is one of:
  - `{"ranges": [[source, offset, length], ...]}` for a reference entry,
    where a literal range is `{"data": "<base64>"}` instead of a triple;
  - `{"json": value}` for a key ending in `zarr.json` (the document as a JSON
    value, not as a string);
  - `{"base64": "..."}` for any other bytes entry.

Numbers in JSON documents are written so that they parse back to the same
binary64 value (any shortest round-trip formatting does this).

## How outputs are compared

Base64 is the standard alphabet with padding (RFC 4648 §4), so equal bytes
have equal strings.

Two outputs are equivalent ([§1.1](../../spec/zarrify.md#11-output-and-equivalence)) if they have the same `sources` (equal
URLs, or data sources with equal bytes), the same
keys, and for every key: equal range lists, equal JSON values, or equal
bytes. In JSON values, two integers compare exactly ([§1.6](../../spec/zarrify.md#16-json-documents) copies an integer
literal with every digit, so `9007199254740993` differs from
`9007199254740992`), and a number against a non-integer by its binary64
value (so `1` equals `1.0`); booleans are not numbers.

`compare.py` also reads every vzip archive by spec/bindings/vzip.md before it compares it:
the independent reader in `conformance/impls/python` (written from spec/bindings/vzip.md alone) must
open it and see the same entries, and the archive must meet spec/bindings/vzip.md's writer
requirements as `conformance/vzip/validate.py` checks them (canonical payloads,
reference bodies, no duplicate names or extra `__vz__/` entries, CRC-32s,
local headers, the page index). A JSON document with a duplicate member is
unreadable too. An archive that fails any of these counts as a crash of the
implementation that wrote it.

## Test inputs

The synthetic files of the fixture directories, one per profile of the registry
(`formats/<p>/fixtures`, beside `formats/<p>/profile.json`, and a group of a profile's inputs,
such as `formats/dicom/series`: tools/paths.py; a file profile's files have its suffixes, a
store profile's directory holds one directory per store), are good first inputs. Their names say what they
exercise, and `unsupported_*`, `edge_reject_*` and `<profile>_reject_*`
inputs must be rejected. A profile's `formats/<p>/conformance/rejects.json` lists
each rejected input of its fixture directory with the start of the message the
reference implementation gives for it; an implementation need not give the same
message. To serve the inputs the way the harness does, run:

```
python tools/proxy.py fixtures /tmp/vzip-proxy-cache 8765
```

Then `http://127.0.0.1:8765/f/<format>/<file name>` is a fixture file, and
`http://127.0.0.1:8765/f/<format>/<store name>/` a fixture store. The same
server also serves remote files at `http://127.0.0.1:8765/u/<id>/<name>`, and
remote stores at `http://127.0.0.1:8765/u/<id>/`, where `<id>` is the
base64url encoding (no padding) of an `https://` URL (a store's ending in
`/`; the server lists it with its own S3 endpoint, [§1.5](../../spec/zarrify.md#15-listing-a-store)). Public test inputs
include:

- `https://ftp.ebi.ac.uk/pub/databases/IDR/idr0096-tratwal-marrowquant/20210609-ftp-ome-tiffs/4000_d11_m5_LT_2%20(20x_01).ome.tiff`
  (OME-TIFF, 487 MB);
- `https://ftp.ebi.ac.uk/biostudies/fire/S-BIAD/015/S-BIAD3015/Files/1-SR_1_9_6hPre-C_MC1.nd2`
  (ND2, 4.6 GB);
- `https://ftp.ebi.ac.uk/biostudies/fire/S-BIAD/077/S-BIAD2077/Files/373_230614_A1_Blk_Reg2_40x.nd2`
  (ND2 Z-stack);
- `https://janelia-cosem-datasets.s3.amazonaws.com/jrc_hela-2/jrc_hela-2.n5/labels/gt/`
  (an N5 COSEM multiscale group, 831 objects);
- `https://janelia-cosem-datasets.s3.amazonaws.com/jrc_hela-2/jrc_hela-2.zarr/recon-1/labels/groundtruth/crop1/ves/`
  (a Zarr v2 OME-NGFF 0.4 multiscale group, read by the OME-Zarr profile);
- `https://livingobjects.ebi.ac.uk/idr/zarr/v0.4/idr0072B/9512.zarr/`
  (an OME-Zarr 0.4 plate from IDR, 24634 objects, path-style listing).

`compare.py --fixtures <dir>` compares only the fixture files and stores under `<dir>` (as
[`mutate.py`](../../tools/mutate.py) writes them, for every profile of the registry): a file below `<dir>/<p>/`
is an input of the profile `<p>` when its name ends in one of the registry's suffixes, and a store
is a directory directly under `<dir>/<p>/`, for each profile `<p>` whose kind is `store` or `both`. `compare.py --local` compares only the
repository's own fixtures, as CI does. `--large` adds the corpus
inputs marked `py-only`, which every implementation but the browser's runs. A mutant of a
fixture in [`REVISED.md`](REVISED.md) compares as its fixture does: without the frozen reference.

When a remote server does not serve an input (a timeout, a reset connection, an HTTP error
after the proxy's retries, or a 404 for the input itself), the proxy answers the request
with 404 or 502 instead of dropping the connection, and `compare.py` reports the input as
`UNAVAILABLE` rather than comparing it, unless every implementation read it anyway (or every one but the
reference, where that is `LEFT OUT`, below). An unavailable input does not fail the run (but an `UNDECLARED`
output of one does, below); the summary names how many there were and their hosts. A 404 for a file beside the input, or for an object of a store, is a probe's answer
and is passed on as it is.

The frozen reference cannot judge every input. `no-ref` inputs (a profile it never had, by the registry, and
the fixtures of [`REVISED.md`](REVISED.md)) run without it. Of the others, `compare.py` reports it as
`LEFT OUT`, says why, and compares `py` with `web` alone, where every other implementation reads the input, and

- the reference rejects it, and they read it with a profile it never had;
- the reference crashes on it, its server having served it, and they read it with a profile it never had; or
- the reference rejects it with a message that names a feature it is known to lack, which `LACKS` in
  `compare.py` lists with the section and the change that added the feature, and they read it with that
  feature's profile.

The last two need two other implementations, to compare with each other (an input marked `py-only`, or a run with
`--no-builtin web`, has one). The summary names each such input, and none fails the run for it. The reference's
crash on a profile it had, any other rejection, and a disagreement between the others fail the run.

An output of any implementation but the reference whose root does not declare a profile of the registry, an
archive with no root `zarr.json` for one, is `UNDECLARED` and fails the run, for refkv's profiles always write
the declaration: even where the others agree, where the reference has no verdict, and where the input's server
failed. `compare.py` runs no layout plugin, whose output's root is the plugin's.

## The built-in implementations, and what a comparison proves

`compare.py` runs three implementations of its own, and compares each output
with the first's:

- `ref`, the reference: `conformance/zarrify/reference/cli.py
  --allow-private-hosts` (the harness serves its inputs from 127.0.0.1, which
  the reader policy refuses by default). For TIFF, ND2, CZI, DICOM, NIfTI, IMS, NDPI and SAFE
  files, and SAFE directories and Zarr v2, OME-Zarr and N5 stores, it runs the frozen Python profiles in
  `conformance/zarrify/reference/refkv_reference/` (what `refkv.zarrify`
  shipped before these formats moved to the IR). What they share with the shipped code
  still is the shipped code, through `refkv_reference/legacy.py`, and their own modules
  changed only in their import paths and as the paragraphs below say. It has no other profile: it rejects any other file. A profile added since
  (its registry entry's `reference` is null, formats/*/profile.json) was
  never implemented outside the core, so it has no reference: its inputs
  (`no-ref` in the corpus) compare `py` with `web` alone. So do the fixtures whose
  layout or verdict a profile changed after the freeze ([`REVISED.md`](REVISED.md)), the stores
  listed the Hub's way, and the inputs the reference cannot judge (`LEFT OUT`, above).
- `py`: `python -m refkv.zarrify --allow-private-hosts`.
- `web`: the browser code under Node, `js/conformance/zarrify.ts
  --allow-private-hosts`.

For every profile, `py` and `web` are one implementation: the Rust core
`rust/refkv-core` (its parsers, schemas, read planner and projections),
built natively for Python and as wasm32 for the browser, each with a host of its
own (the I/O, the reader policy, a store's listing and the choice of its profile, and
the archive writer). The CLI (`rust/refkv-cli`) is a third host of the same core, which
`compare.py` does not run: `just cli-identical` checks that it writes `py`'s archives,
byte for byte. Their `refkv_source` references the source's bytes
([conventions §8](../../spec/conventions.md#8-the-sources-bytes)), which the reference does not
write. So:

- `ref` against `py` and `web`, outside `refkv_source`: proves that the IR path
  writes the hierarchy, references and data sources an independent
  implementation (the frozen one) writes, and rejects the same inputs. The
  sources compared are those the other entries use, in order of first use,
  and references name them by URL or bytes: a store's objects only
  `refkv_source` referenced, and the order a profile gives its url sources,
  do not count. It is
  the same check as before the switch-over, with one of its two sides now the
  core.
- `py` against `web`, entirely (`refkv_source` included): proves that the two
  hosts drive the core alike and write the same archive contents (the native
  and wasm32 builds agree, and so do the Python and browser drivers and
  writers, listings and choosers). It no longer proves that two independent
  implementations of the convention agree: the parsers, checks and projections
  exist once. That independence now rests on the frozen reference, which stops at
  what it does today.

From revision 21 (TIFF, ND2, CZI) and 26 (the other profiles the reference has) until refkv#459
step 2d, `refkv_source` was the source's IR mirror, and `compare.py` checked it on its own: that
it loaded, rebuilt the source and was canonical. Since step 2d it references the source's bytes,
whole, and holds no IR; the core proves that every IR's leaves partition its source
(`rust/refkv-core/tests/partition.rs`).

**The frozen reference records the revision it implements.** The frozen
profiles have their own revision constants
(`conformance/zarrify/reference/refkv_reference/revision.py`,
`conformance/zarrify/reference/ts/revision.ts`): 20 for TIFF, ND2 and CZI,
the last revision before the mirror, and 25 for DICOM (`DICOM_REVISION`), NIfTI
(`REVISION_25`), IMS (`IMS_REVISION`), NDPI (`REVISION` in each `ndpi/zarrify`)
and SAFE, Zarr v2 and N5 (`STORES_REVISION`), the last before they moved to the IR (revision 26),
which their roots record with their old `vzip_source`; nothing else in them changed
(an edit made so that a reference archive does not claim a revision it does not
implement), but for the frozen IMS code's citations of the subsections of revision 25's
[IMS §5](https://github.com/d-v-b/refkv/blob/history/zarrify-ims-r25/spec/virtualize/ims.md#5-source-metadata), which point
at that snapshot, since [IMS §5](../../formats/ims/spec.md#5-source-metadata) no longer has
them. `compare.py` drops the frozen revision a reference root records (the shipped
code records none since revision 29). For NIfTI it also leaves out of
that root's source metadata the members the mirror held instead, until step 2d (`header_rest`,
`extender`, `extensions`, `extensions_truncated`, `unparsed` and `trailing`: raw
bytes, and paths of the reference's `vzip_source` arrays), and reads the shipped
code's NIfTI edge-chunk padding, a range of the output's zero data source since
[nifti.md §7.2](../../formats/nifti/spec.md#72-chunks) changed, as the literal range of
its bytes that the reference writes (`literal_padding`), so that the zero data source
drops out with the sources no compared entry uses. It also leaves out of the shipped
code's root image the `omero` of TIFF and NDPI, added after the freeze (`without_added`). It
reads the reference's integers past 2^53 − 1 as the exact JSON integers the shipped code writes
since [conventions §6](../../spec/conventions.md#6-source-metadata-as-json) made every integer one:
the strings of their digits, in a member that holds numbers only (a DICOM attribute of an integer
VR, an IMS attribute of an integer datatype, NIfTI's header, NDPI's `ExposureTime`, a SAFE node's
source metadata),
and ND2's tag `{"int": digits}`, which ND2 has no longer (and so a record named `int` alone, which
the reference writes as pairs). And it reads an integer read from text outside the range its
format declares or its convention sets (a DICOM `IS` value's, an ND2 XML variant's runtype's, a
SAFE value's), which the reference writes as an integer, its digit string or the tag, as the text
the shipped code writes, in those values only (`with_exact_integers`, `exact_integers.py`). One
difference it does not read away: a DICOM `IS` value with a value that is not a valid `IS` has no
typed values in a gathered sequence's bounds since then
([dicom.md §5.2](../../formats/dicom/spec.md#52-the-datasets-as-json)), so a sequence whose
bounds that changes is gathered by one and not the other, and diverges; no input of the corpus
has one.
It drops the size the shipped root's `source` gives a file, and reads DICOM's `BulkDataURI`,
`pixel_extra`, `trailing`, `pixel_unreferenced` and `pixel_fragments` away on both sides: the
reference names paths of its `vzip_source`, the shipped code byte ranges of the file.
So these are the only differences it does not report, outside `refkv_source`: the revision
number, the names the reference keeps (below), those members, that `omero`, the padding's
form, those integers, the source's size, DICOM's bulk data, and the sources no compared entry
uses, with the order of the url sources (above). A
profile added since (such as MRC) has no reference, and compares `py` with `web` alone, as
does a fixture of [`REVISED.md`](REVISED.md).

**Stores, since revision 26,** are on the core too (its `zarr2`, `n5` and `safe` store
formats), and compared as TIFF, ND2 and CZI are. `ref` runs the frozen store dispatch
(`refkv_reference/store.py`), which sends a store to the frozen Python profile its root keys
select: `refkv_reference/zarr2`, `n5`, `safe`, or `ome_zarr`, which builds on the Zarr v2 one.
Their roots record revision 25 (`STORES_REVISION`, in `revision.py` and `revision.ts`), which
`compare.py` also drops.

Their TypeScript twins are in `conformance/zarrify/reference/ts/`, with the dispatch in
`store.ts`, which also refuses a store of safetensors files, since the frozen reference never
had that profile. `compare.py` does not run them; the Node tests and some verify scripts do.

OME-Zarr goes through the `zarr2` store format: after reading the node documents it decides
whether the root declares OME-NGFF 0.4, and its OME layer gives OME-Zarr's hierarchy. The
safetensors store form has no reference, and compares `py` with `web` alone.

**The frozen reference keeps the names of its revisions.** Revision 27 renamed
the source metadata node `vzip_source` to `refkv_source`, the convention's
property `vzip_virtualized` to `refkv_zarrified`, and moved the convention
metadata's URLs from d-v-b/vzip to d-v-b/refkv. The frozen profiles still write
the old names, so that their output is what their revisions wrote, byte for
byte: they take what they share with the shipped code from
`conformance/zarrify/reference/refkv_reference/legacy.py` and
`conformance/zarrify/reference/ts/legacy.ts`, which are the shipped `common`
modules but for those names, and which translate them (`current_names`,
`currentNames`). `compare.py` reads a reference output that has the old names
with the current ones (`at_revision`), and the codecs renamed since as the shipped code names
them (`CODEC_NAMES`), and leaves out its source metadata node
under either name; the tests that compare the frozen profiles with the Rust core
do the same (`python/tests/ir/ir_helpers.py`, `js/test/ir/compare.ts`).

**The frozen reference stays.** The frozen implementations
(`conformance/zarrify/reference/refkv_reference`, which `ref` runs, and
`conformance/zarrify/reference/ts`) are kept, changed only as this section says, as the
independent check of the IR path's hierarchy, at least until
the conventions have been revised around the IR and CI has run on the IR path
for a while. Whether and when to delete them is the user's decision.
