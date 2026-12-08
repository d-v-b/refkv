# Zarrifying files and stores as Zarr in refkv

Profiles version: 0 (**draft**)

Changes: [changes/zarrify/](changes/zarrify/), one file per change.

## 1. Introduction

To **zarrify** a file or store is to present it as Zarr without copying it:
its chunks are references to the input's own bytes. A **zarrifier** reads
the structure of a file or of a chunked array store (the formats of the table below), and writes a
vzip archive ([spec/bindings/vzip.md](bindings/vzip.md)) that presents its data as a Zarr v3
hierarchy, in the layout of the format's convention ([§2](#2-the-zarr-layout)):
- an image as an OME-Zarr dataset (an OME-Zarr 0.4 store as an OME-Zarr 0.5 one; a Sentinel-2
  SAFE product as a GeoZarr one);
- a Zarr v2 or N5 store as a Zarr v3 hierarchy, and a Zarr v3 store, listed or zipped, as itself;
- the formats that are not images as arrays with no OME-NGFF metadata: MP3's and FLAC's audio
  samples, MP4's tracks, GRIB's fields (georeferenced with GeoZarr), HDF5's groups and datasets
  (in hdmf-zarr's form) and NumPy's arrays.

The data stays where it is: each Zarr chunk is a reference to byte ranges of
the file, or to a whole object of the store. This document specifies, for
each supported input format (a **profile**), exactly which archive a
zarrifier produces, so that independent zarrifiers produce the same
output from the same input.

This document holds what every profile shares: the input, the output and how
outputs compare ([§1](#1-introduction)), and the common parts of the output ([§2](#2-the-zarr-layout)). Each profile
is a document of its own, `formats/<name>/spec.md`, numbered on its own and cited by its name
([Profiles](#profiles)); its registry entry, `formats/<name>/profile.json`, holds its identity.
The table, rendered from the registry, lists them:

<!-- profiles:spec-table -->
The table is rendered from the registry, [formats/](../formats/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/zarrify.html#1-introduction).
<!-- /profiles -->

The table says which profiles read a single file (a **file input**), which a store of many
objects (a **store input**, [§1.4](#14-store-inputs)), and which either. Some file
profiles are named by a file and read it, with the files beside it, as a store they probe
rather than list: [§1.8](#18-files-read-as-stores) lists them. [Appendix A](#appendix-a-conformance) is informative:
the implementations and how they are compared.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be
interpreted as described in RFC 2119.

### 1.1 Output and equivalence

A zarrifier's **output** is an archive description:

- a **source table**: a list of `url` sources and `data` sources (spec/refkv.md
  [§5](refkv.md#5-source-table)), and
- a set of **entries**: keys, each with either bytes or a list of ranges
  ([spec/refkv.md §2](refkv.md#2-data-model), [§4](refkv.md#4-messages)).

An entry with bytes is a **bytes entry**; one with a list of ranges, a **reference entry**,
whose bytes are its ranges' bytes, in order. <a id="type-range"></a>**`Range`**, a range of
a reference entry, is one of:

| range | written | its bytes |
|---|---|---|
| a source range | `(i, offset, length)` | `length` bytes of source `i`, from `offset`: of a `url` source: the input, source 0, for a file input; for a store input or a file read as a store ([§1.8](#18-files-read-as-stores), whose source 0 need not be the input), an object, in order of first use ([§1.2](#12-input); the DICOM store form's, [dicom.md §9](../formats/dicom/spec.md#9-the-store-form), aside), or of a data source ([§1.2](#12-input)), whole, or a zero data source's first `length` bytes; in a plugin's output ([spec/layout.md](layout.md)), any `length` bytes within a data source, from `offset` |
| a literal range | a literal of `d` | the bytes `d`, which the entry carries ([spec/refkv.md §4.2](refkv.md#42-range)) |

A format's chunk tables ([conventions §11.5](conventions.md#115-layout-tables)) give each
chunk's ranges in these terms.

Two outputs are **equivalent** when they have the same source table (the
same sources in the same order: `url` sources with the same URLs, `data`
sources with identical bytes), the same set of keys, and for every key:

- **reference entries:** the same list of ranges, in order. A range is a
  source range `(i, offset, length)` of source `i`, or a **literal** range
  of given bytes ([spec/refkv.md §4.2](refkv.md#42-range)), and two ranges are the same only if both are
  source ranges with equal sources, offsets and lengths, or both are literal
  ranges with identical bytes;
- **JSON documents** (keys ending in `zarr.json`): equal JSON values; in a plugin's output, a
  `zarr.json` that is not JSON is compared by its bytes.
  Objects compare by key and arrays by order; whitespace and key order do
  not matter. Numbers compare by value:
  - a number written as an integer (an optional `-` and digits, with no
    fraction and no exponent) has its exact value, every digit, however
    large, since [§1.6](#16-json-documents) copies such numbers exactly;
  - any other number has its IEEE 754 binary64 value ([§1.3](#13-arithmetic));
  - two numbers are equal when their values are mathematically equal. An
    integer and a binary64 value are equal only if the binary64 value is
    exactly that integer: `3`, `3.0` and `3e0` are equal, and so are
    `9007199254740992` and `9007199254740992.0`, but `9007199254740993` is
    not equal to `9007199254740993.0`, whose binary64 value is
    9007199254740992. `-0`, `0` and `-0.0` are all equal.

  A writer that holds a binary64 value that is an integer beyond 2^53 − 1
  must therefore write it with its exact digits, or with a fraction or an
  exponent: JavaScript's `JSON.stringify` writes 2^64 as
  `18446744073709552000`, an integer literal of another value;
- **other bytes entries:** identical bytes, except a deflated coordinate
  chunk of a dataset layout ([conventions §9](conventions.md#9-dataset-layouts)),
  compared by the values it decodes to.

**The source's bytes.** Every output a profile writes references the source's bytes under
`refkv_source`, as [conventions §8](conventions.md#8-the-sources-bytes) says: a file whole, at
`refkv_source/file`, or each object of a store that no other entry references whole, at
`refkv_source/objects/<k>`. They are compared entry for entry, like the rest of the output. They
record nothing of how a zarrifier read the source, so two zarrifiers that read it differently
give the same entries.

The archive's byte layout (entry order, compression, page index) is the
writer's choice and is not part of the output. Neither are the sources'
pins and the ranges' checksums ([§1.2](#12-input)): an `etag` pin depends on what the
server sent, and checksums are optional. Nor is the root's provenance, its member
`refkv_provenance` and that convention's CMO ([spec/provenance.md §3](provenance.md#3-not-part-of-the-output)),
which names the program that wrote it. A zarrifier that records checksums
does not join a shard's ranges across its inner chunks ([§2.1](#21-virtual-shards)), so
outputs are compared between zarrifiers that both record checksums or both do not. Two zarrifiers conform to
the same profile revision ([Profiles](#profiles)) if they produce equivalent outputs for every input
that the profile accepts, and both reject every input it rejects.

### 1.2 Input

A zarrifier is given a URL, `U`. `U` MUST be a valid absolute URI;
zarrifiers do not normalize it. If `U`'s path ends in `/`, the input is a
**store input**, read as [§1.4](#14-store-inputs) says, and the profile is chosen there; the
rest of this section is about **file inputs**, where `U` is the URL of one
file. (An implementation MAY also accept a local file or directory, with `U`
the URL it will be served from: a directory is a store input, listed as
[§1.5](#15-listing-a-store) says. It MAY also accept a local file or directory by its `file:` URL
([RFC 8089](https://www.rfc-editor.org/rfc/rfc8089)), which it reads as the local file or
directory that URL names, whether or not the application registered a store for it; the output is
then the one that local file or directory gives, a directory's under the rule of
[§1.4](#14-store-inputs).)

**Registered stores.** An implementation MAY read `U` with an **object store** the
application provides for a prefix of `U` (as [spec/refkv.md §6.7](refkv.md#67-reader-policy)'s
registered stores are), such as the store of an S3 bucket for `s3://bucket/`: it reads a file's
size and ranges with that store, and lists a store input with it
([§1.5](#15-listing-a-store)). `U` may then have any scheme the application provides a store
for. Such a file's `etag` pin is the strong entity tag that the store gives for the object, if any.

For a file input, the output's source table is source 0, a `url` source
whose value is `U` as given, followed by the output's **data sources**, if
its profile defines any (a file read as a store has the sources of
[§1.8](#18-files-read-as-stores) instead). Source 0 carries pins ([spec/refkv.md §5.1](refkv.md#51-pins)):

- a `size` pin, the file's size;
- an `etag` pin when every response the zarrifier received for the file
  (to `HEAD` and to range requests) had an `ETag` header with the same
  strong entity tag; none when a response had none, or a weak one. Two
  responses with different strong tags mean the file changed while it was
  read: the zarrifier fails (it does not reject). A zarrifier that read
  the file from somewhere other than `U` (a local file served at `U`) pins
  no `etag`.

**Checksums.** A zarrifier MAY, when asked to, record on every range of
a `url` source the CRC-32C of its bytes ([spec/refkv.md §4.2](refkv.md#42-range)). That reads every
byte the output references, pixel data included, so it is off by default;
it is the one exception to "Structure only" below, and changes nothing else
in the output. An output whose payload exceeds 65519 bytes only because of
its checksums is a failure, not a rejection: for an output a profile writes without a plugin,
each range of a `url` source is counted with the most bytes its `crc32c` field takes, 6 (a tag,
and a varint of 32 bits), so whether it fails depends on the output's ranges, never on the bytes
they read (a plugin's output is measured as [spec/layout.md §4](layout.md#4-sealing-the-output)
says). A data source is a `data` source
([spec/refkv.md §5](refkv.md#5-source-table)) holding a byte string that a profile names as **shared**: one
that many references would otherwise each read from the file, or each carry
as a literal, such as a JPEG header. The data sources are the distinct
shared byte strings of the output, numbered after source 0, from 1, **in order of first
use**: over the reference entries in the order of their keys, compared as UTF-8 byte strings,
and within a reference in order of its ranges, the first range that uses a byte string
not yet in the table adds it as the next source. Every output a profile writes without a plugin
is numbered by this one rule, its `url` sources first, by their first use, then its data
sources, from the first index after them: a store input's ([§1.4](#14-store-inputs)), a file read
as a store's ([§1.8](#18-files-read-as-stores)); so is an output a caller builds with
`refkv.build` (docs/build.md), whose source 0 is its input only when it has one input, a file
read as a file input. Two outputs are numbered otherwise: a
plugin's ([§1.9](#19-sources-beside-the-input), **Sources and order**), and the DICOM store form's
([dicom.md §9](../formats/dicom/spec.md#9-the-store-form)), whose table this document does not fix. A range that uses a shared
byte string `d` in data source `i` is `(i, 0, len(d))`, the whole source,
but for a **zero data source**: `n` zero bytes, `n` the most zero padding
any reference of the output holds, of which a reference padded with `p`
zero bytes names the first `p`, `(i, 0, p)`. Every other range of a
reference is a range of source 0 or a literal range. A profile that defines
shared byte strings says so: the TIFF
([tiff.md §7](../formats/tiff/spec.md#7-tiff-profile), JPEG tiles), NDPI
([ndpi.md §7](../formats/ndpi/spec.md#7-ndpi-profile), JPEG headers), SAFE
([safe.md §8](../formats/safe/spec.md#8-safe-profile), JPEG 2000 main headers) and VSI
([vsi.md §9](../formats/vsi/spec.md#9-vsi-profile), JPEG prefixes) profiles do, and the TIFF
([tiff.md §7.3](../formats/tiff/spec.md#73-chunks), short last strips), QPTIFF
([qptiff.md §7](../formats/qptiff/spec.md#7-qptiff-profile), short last strips), NIfTI
([nifti.md §7.2](../formats/nifti/spec.md#72-chunks)), MRC ([mrc.md §8.2](../formats/mrc/spec.md#82-chunks)),
FITS ([fits.md §9.4](../formats/fits/spec.md#94-chunks)), NRRD
([nrrd.md §8.5](../formats/nrrd/spec.md#85-chunks)), HDF5 ([hdf5.md §8.4](../formats/hdf5/spec.md#84-chunk-references))
and NumPy ([npy.md §8](../formats/npy/spec.md#8-numpy-profile)) profiles do for a zero data source;
for a profile that defines none, the table is source 0 alone.

**Choosing the profile.** The file's profile is chosen before it is read, and apart from that
reading: a profile its signature or detector chooses reads the file alone, rejects a file it does
not accept, and does not hand it to another profile but for one that neither chooses (`chosen_by`,
below). `H` is the file's first `min(552, size)` bytes. Each file profile's
document states its **signature**, a test on `H` (a test that needs a byte beyond `H` does not
match), or its **detector**, a test of the file that may read ranges past `H`, each named by the
bytes read before it; and its registry entry (`formats/<name>/profile.json`) their precedence,
`sniff`. The signatures and detectors are tested in ascending precedence, those of equal
precedence in order of the profiles' names, and the first that matches chooses the profile: a
profile whose files are also another's precedes it (NDPI's and QPTIFF's detectors precede TIFF's
signature). A detector that needs more than 16 rounds of reads in all is not cheap: the file is
rejected, and may be read by naming its profile ([§1.7](#17-named-inputs-and-layouts)). What the
choice reads past what the host holds already is read within the caller's limits `requests` and
`bytes_read` ([§1.10](#110-limits)), each range a request, and counts toward the chosen profile's
run's, whose parser is given those bytes without reading them again: a read past either limit
refuses the file, naming it, before it is made. A profile that reads the file with the files
beside it ([§1.8](#18-files-read-as-stores)) starts its run afresh: what the choice read counts
toward no run's. When none
matches, the same is done with the late signatures of those documents that state one, tests on
`L`, the file's first `min(65600, size)` bytes. A host that reads no further than a signature needs reads `H` first, and
`L` only then. A file that no signature matches, and whose first bytes are a gzip member's
(`1F 8B 08`), is tested again, by the signatures of the profiles whose documents say they read a
file gzipped whole: `H` is then what those bytes inflate to, at most its first 552 bytes, in the
same order. Any other file that no signature or detector matches is rejected.
A file profile whose `sniff` is null has neither: the reading of another profile, its registry
entry's `chosen_by`, chooses it (the HDF5 profile's chooses IMS and H5J). A profile with a
detector may name a `chosen_by` too, the profile whose reading it refines (TIFF's, for NDPI and
QPTIFF), which then does not choose it. A store's profile is chosen before it is read too, by its
root keys and then by the detectors of the specializations of the profile they choose (OME-Zarr's,
of Zarr v2: [§1.4](#14-store-inputs)). The precedences, rendered from the registry, by
profile name:

<!-- profiles:sniff-table -->
The precedences are rendered from the registry, [formats/](../formats/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/zarrify.html#12-input).
<!-- /profiles -->

**Rejection.** A zarrifier MUST reject an input the profile does not
accept, producing no output. That includes every input that is not well
formed as this document describes it: a read outside the file, a structure
that is truncated or inconsistent, a value of the wrong type or out of range,
an offset or length above 2^53 − 1. Being unable to read the input (a
network error) is not a rejection; the zarrifier fails instead. An
implementation MAY also fail, rather than reject, when an input exceeds a
resource limit that it states ([Appendix A](#appendix-a-conformance)); a failure is not an output, so it does
not affect equivalence.

**Budgets.** A source of `Z` bytes is rejected when refkv's parse of it would describe more than
`N = 2^22 + floor(Z / 4)` structures, counting a repeated structure once (`budget: more than N IR
records (limit "records")`), or more than `M = 2^30 + Z` counting each repeat (`budget: more than M
IR elements (limit "elements")`), `N` and `M` in decimal; for a store, or a file read as a store, of
`o` objects of `Z` bytes in all, `N = 2^22 + floor(Z / 4) + 4 × o` and
`M = 2^30 + floor(Z / 4) + 4 × o`. These bound what a small input makes refkv do; how refkv counts
is its own ([design/IR.md](../design/IR.md), **Limits**). A caller may set these limits, and those
of the stored arrays, in place of their defaults ([§1.10](#110-limits)).

**Reader policy.** A zarrifier reads a remote input under a reader policy
([spec/refkv.md §6.7](refkv.md#67-reader-policy)) that the application chooses,
applied to every request it makes for the input: a file's, and a store's
listing and object reads ([§1.4](#14-store-inputs), [§1.5](#15-listing-a-store)), each redirect target checked before it
is requested. A request the policy refuses is a failure, not a rejection
([Appendix A](#appendix-a-conformance) gives the implementations' defaults).

**Structure only.** The output MUST NOT depend on the file's pixel data. A plugin layout
([spec/layout.md](layout.md)) is bound by this too, with no exception beyond the checksums below:
the coding parameters it reads from the IR are structure, as they are for the profile.
(Reading blocks that happen to include pixel bytes is fine.) Coding
parameters are structure, not pixel data, and an output may copy them: the
data sources and literals of the TIFF and NDPI profiles hold JPEG markers
and tables (quantization and Huffman tables, frame and scan headers, restart
intervals), and those of the SAFE profile JPEG 2000 marker segments (SIZ,
COD, QCD, COM, SOT, and empty packet headers), which describe how the pixels
are coded but encode none of them.
Entropy-coded data, from which pixels are decoded, is only ever referenced
as ranges of source 0.

**Evaluation order.** Whether an input is rejected never depends on the
order in which a zarrifier reads or checks things: each profile lists what
is checked, and every listed check applies whether or not its value ends up
in the output.

**References stay in the file.** Every range of source 0 MUST lie within
the file (`offset + length ≤` the file's size; a range of a data source is
the whole source), every reference entry's
payload MUST be at most 65519 bytes, and every key MUST be at most 65535 bytes in UTF-8 and MUST
NOT start with `__vz__/` (the ZIP binding's own, [spec/bindings/vzip.md](bindings/vzip.md));
otherwise the input is rejected. The first two hold for every
reference of a plugin's output ([spec/layout.md §4](layout.md#4-sealing-the-output)), where a
range of a data source may be any bytes within it, and one that breaks them is a failure of the
call, not a rejection of the input. The
payload ([spec/refkv.md §4.4](refkv.md#44-reference-payloads), [§4](refkv.md#4-messages)) of a single range is its `Range` message: for a
source range `(i, o, n)`, `0x08 varint(i)` if `i > 0`, then `0x18 varint(o)`
if `o > 0`, then `0x20 varint(n)` if `n > 0` (fields 1, 3 and 4); for a
literal range of bytes `d`, `0x2A varint(len(d)) d`. The payload of several
ranges is a `Concat` message: for each range, `0x0A varint(len(r)) r`, where
`r` is that range's `Range` message. `varint` is the protobuf base-128
encoding (1 byte below 2^7, 2 below 2^14, and so on).

**The references' budget.** A profile bounds how many references it writes,
so that a small input cannot make a large output. Each chunk it references is one
**reference** (for a sharded array, each inner chunk, counted before the chunks are put in
shards, [§2.1](#21-virtual-shards)), but for a chunk that joins strips
([tiff.md §7.3](../formats/tiff/spec.md#73-chunks)) each strip it joins is one, and the chunk none of its
own; a reference whose ranges of the file (or of the store's objects) are, in order,
an earlier reference's, whatever structures or pieces of structures they are cut from, is also one
**repeat** (a reference of no such range is none), as when two chunks name one structure of the
source that two others share. The references to the source's bytes
([conventions §8](conventions.md#8-the-sources-bytes)) are not counted. A zarrifier MUST reject an input
whose output would have more than `2^22 + 4 × Z` references, `Z` the source's size (for a
store, its objects' total size), with the message `budget: more than N refs (limit "references")`,
or more than 2^20 repeats, with the message `budget: more than 1048576 repeats (limit "repeats")`
(`N` in decimal, the limit's value where the caller sets it, [§1.10](#110-limits)). The budget bounds the base a plugin layout is built from, not the plugin's
output, which may put one reference at many keys and make references of its own. The
budget applies to the CZI, DICOM, FITS, FLAC, HDF5, IMS, LIF, MP3, MP4, MRC, NDPI, NIfTI,
NumPy, NRRD, QPTIFF, safetensors (both its forms), TIFF and VSI profiles; the GRIB, ND2 and
SAFE profiles and the store profiles bound their outputs by their own rules.

### 1.3 Arithmetic

Where this document computes a number (a scale, a size), it is computed in
IEEE 754 binary64 arithmetic, in the order written, with each operation
rounded to nearest. Decimal strings are converted to binary64 by correct
rounding. Integers are exact. A number that would be infinite or NaN rejects
the input. In JSON documents, integers (shapes, counts, codec parameters) are
written as integers; a computed number such as a scale MAY be written either
way (`1` or `1.0`), since outputs compare numbers by value ([§1.1](#11-output-and-equivalence)).

**Whitespace** in this document means the XML whitespace characters: space,
tab, CR and LF (U+0020, U+0009, U+000D, U+000A). **Digits** are the ASCII
digits `0`–`9`.

### 1.4 Store inputs

A **store** is a set of **objects**, each a byte string named by a
**key**, as in an S3 bucket or a directory tree. A store input is given by
its **store URL** `U` ([§1.2](#12-input)), whose path ends in `/`; it names the store
whose objects are the objects under `U`.

**The store URL.** `U` MUST have the scheme `http` or `https` (in any
case), an authority without userinfo, and no query or fragment component
(not even an empty `?` or `#`); otherwise the input is rejected. (An
implementation that reads a local directory uses the URL the directory will
be served from, which MUST satisfy the same rules, or the directory's own `file:` URL: one with
no authority, or the authority `localhost`, whose path ends in `/` and names that directory, with
no query or fragment. A `file:` store URL names no other store, so that an output cannot claim
one directory's files as another's, nor a store on another host. A store read with a
[registered store](#12-input) may have that store's scheme.)

**The objects.** The store is listed as [§1.5](#15-listing-a-store) says. Each listed key `K`
begins with the prefix `P` ([§1.5](#15-listing-a-store)); its **relative key** is `K` without
`P`. A listed object is **ignored** when its relative key is empty, ends in
`/`, contains an empty segment (`//`), or has a segment `.` or `..`
(segments are the parts between `/`). An ignored object is not read, and
its relative key is **recorded** unless its size is 0 and its relative key
is empty or ends in `/` (a folder marker, which some tools write): the
output keeps the recorded keys ([conventions §8](conventions.md#8-the-sources-bytes)), so that
no listed object is dropped without a trace. The store's objects are the
listed objects that are not ignored, each with its relative key and its
**size**, the listed size. From here on "key" means the relative key. A **directory**
is a key prefix that ends just before a `/`: the store's directories are
the root (the empty path) and every `d` such that some key starts with
`d/`. The path of a node of the output is a directory's path. A store of more than 2^24 objects
is rejected, with the message `budget: more than 16777216 objects (limit "objects")`, a limit the
caller sets ([§1.10](#110-limits)).

**Choosing the profile.** The store's profile is chosen before it is read, and apart from that
reading, as a file's is ([§1.2](#12-input)). The keys at the root (keys without a `/`)
decide, by the first row that matches:

| root keys | |
|---|---|
| `.zarray` or `.zgroup` | OME-Zarr profile ([ome-zarr.md §11](../formats/ome-zarr/spec.md#11-ome-zarr-profile)) if the store declares OME-NGFF 0.4 (below), else Zarr v2 profile ([zarr2.md §7](../formats/zarr2/spec.md#7-zarr-v2-profile)) |
| `attributes.json` | N5 profile ([n5.md §8](../formats/n5/spec.md#8-n5-profile)) |
| `manifest.safe` | SAFE profile ([safe.md §8](../formats/safe/spec.md#8-safe-profile)), directory form |
| `info` | Neuroglancer precomputed profile ([precomputed.md §11](../formats/precomputed/spec.md#11-neuroglancer-precomputed-profile)) |
| `zarr.json`, and none of the keys above | Zarr v3 profile ([zarr3.md §7](../formats/zarr3/spec.md#7-zarr-v3-profile)), listed form. (A root with `.zarray` or `.zgroup` too is Zarr v2's, whose convention keeps the `zarr.json` as an other object.) |
| none of these, and a key at any depth that ends in `.safetensors` | safetensors profile ([safetensors.md §9](../formats/safetensors/spec.md#9-the-store-form)), store form |
| none of these, and a key at any depth that ends in `.dcm` | DICOM profile ([dicom.md §9](../formats/dicom/spec.md#9-the-store-form)), store form, in the Python binding alone: other implementations reject such a store |
| anything else, including an empty store | rejected |

**Declaring OME-NGFF 0.4.** The test is OME-Zarr's detector, made before the store is read. It
reads at most three documents, by [§1.6](#16-json-documents), in this order, within the
caller's limits ([§1.10](#110-limits)) as the profile's run reads, whose reads they count toward: a
document or a read past one of them refuses the store, naming the limit. A document that
[§1.6](#16-json-documents) rejects fails the choice: no profile is chosen, and the input is
rejected with that document's message followed by `: the profile could not be chosen: name the
input's profile`. Such a store is read only when its profile is named
([§1.7](#17-named-inputs-and-layouts)): named as `zarr2`, it is read by the Zarr v2 profile, which
rejects that document if it reads it; named as `ome-zarr`, it is tested again once read, and such a
document rejects it.
In it, a **relative path** is a string of one or more segments separated by
`/`, none of them empty, `.` or `..`; the **attributes** of a path `p` are
read only if the store has both objects `p/.zgroup` and `p/.zattrs`
(`.zgroup` and `.zattrs` for the root), and are then the document
`p/.zattrs` if it is an object (otherwise there are none). A set of
attributes `A` **declares 0.4 multiscales** if its member `multiscales` is
an array with an element that is an object whose member `version` is the
string `"0.4"`.

1. If the store has an object `.zarray`, or the root has no attributes, the
   store does not declare OME-NGFF 0.4. Otherwise let `A` be the root's
   attributes.
2. The store declares OME-NGFF 0.4 if `A` declares 0.4 multiscales, or `A`'s
   member `plate` or `well` is an object whose member `version` is the
   string `"0.4"`.
3. Otherwise, if `A` has no member `bioformats2raw.layout`, it does not.
   If it has one, the **first image** `q` is found:
   - if `A` has a member `plate`: if `plate` is an object whose member
     `wells` is a nonempty array whose first element is an object whose
     member `path` is a relative path `w`, and the attributes of `w` have a
     member `well` that is an object whose member `images` is a nonempty
     array whose first element is an object whose member `path` is a
     relative path `f`, then `q` is `w/f`; otherwise there is none;
   - otherwise `q` is the first element of the member `series` of the
     attributes of `OME`, if that is a nonempty array whose first element
     is a relative path, and `0` if not.

   The store declares OME-NGFF 0.4 if there is a `q` and its attributes
   declare 0.4 multiscales.

(These are the forms OME-NGFF 0.4 gives an image, a plate, a well and a
bioformats2raw collection at the root. A 0.4 group below a root that does
not declare 0.4 is read by [zarr2.md §7](../formats/zarr2/spec.md#7-zarr-v2-profile), with its attributes unchanged.)

**Reading an object.** A zarrifier reads an object whole: the bytes
`[0, size)` of the object's URL (below), with HTTP range requests, or from
the local file. A response that does not have the listed size is a
failure, not a rejection (the store changed while it was read). A profile
reads only the metadata documents it names; it never reads a chunk object.
(**Structure only**, [§1.2](#12-input), applies: the output never depends on a chunk's
bytes, only on its key and size.) The SAFE profile and the files read as stores
([§1.8](#18-files-read-as-stores)) are the exceptions: the SAFE profile
reads its band files in ranges (their boxes, main headers and tile-part
headers), with HTTP range requests, and a response that is not of the
requested length is a failure ([safe.md §8.2](../formats/safe/spec.md#82-objects-and-reading)).
The safetensors profile's store form is another: it reads each shard's header in ranges, in
the same way ([safetensors.md §9.3](../formats/safetensors/spec.md#93-reading-and-checks)). So is
the Zarr v3 profile, asked for its stored arrays in full (never by `zarrify` alone): it reads the
index of each shard of a sharded array in a range, for the array's stored description, on which
the output does not depend ([zarr3.md §7.2](../formats/zarr3/spec.md#72-reading)).

**Object URLs.** The **base** of the store is `U`, but for a Hub store
([§1.5](#15-listing-a-store)), whose base is the URL it gives its files at the
pinned commit. The URL of the object with key `k` is the base followed by
`k`'s UTF-8 bytes with every byte that is not an unreserved character
(`A`–`Z`, `a`–`z`, `0`–`9`, `-`, `.`, `_`, `~`), a sub-delim
(`!$&'()*+,;=`), `:`, `@` or `/` written as `%` and two uppercase hex
digits (the encoding of [spec/refkv.md §5](refkv.md#5-source-table) for local paths). For example, the key
`a b/0.0` of the store `https://h/x/` has the URL `https://h/x/a%20b/0.0`,
and the key `config.json` of the Hub store
`https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017/tree/main/` has the URL
`https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017/resolve/1bae0e1088993b9b82de08f59de5be5a34e42170/config.json`.

**Source table and chunk references.** A profile names the **chunk
objects** of each array: objects whose keys are chunk keys of the array,
and the other objects it references whole ([ome-zarr.md §11.2](../formats/ome-zarr/spec.md#112-chunks-and-ome-xml), the only one that does).
Of these, an object of size 0 is not used: it has no entry (so the chunk
reads as the fill value) and no source, and its key is among the empty objects' keys
([conventions §8](conventions.md#8-the-sources-bytes)). Every other chunk object `k` gives
one entry, whose key is `k` itself, referencing the whole object. Every
other object of the store whose size is not 0 gives one entry `refkv_source/objects/<k>` (with
the last segment escaped as [conventions §8](conventions.md#8-the-sources-bytes) says, so that no
entry reads as a Zarr document), referencing it whole in the same way. The
source table is one `url` source per such entry, with a `size` pin, the
object's listed size ([§1.5](#15-listing-a-store)): the URL of its object. The sources are in ascending order of their entries' keys,
compared as UTF-8 byte strings (which is the order of Unicode code points),
and the entry with key `k` at position `i` of that order has the single
range `(i, 0, size)`. No other entry is a reference, and a store input's
output has no data sources ([§1.2](#12-input)). The SAFE profile is an exception: its
url sources are one per object that some reference uses, and data sources
follow them, and its references are ranges within objects
([safe.md §8.8](../formats/safe/spec.md#88-the-source-table)). The safetensors profile's store form is
another, in the same way ([safetensors.md §9.4](../formats/safetensors/spec.md#94-chunks-and-sources)).

These rules replace [§1.2](#12-input)'s **References stay in the file** for the store profiles of
this section (but for the SAFE profile and the safetensors store form, whose payloads are checked
as [§1.2](#12-input) says): each range lies within its object by construction, and its payload is
far below 65519 bytes, with its checksum too. The DICOM store form's references are its files'
([dicom.md §9](../formats/dicom/spec.md#9-the-store-form)), each checked as its file's output is. An output key MUST be at most 65535 bytes in UTF-8 and MUST NOT
start with `__vz__/`; otherwise the input is rejected.

**Rejection and failure.** [§1.2](#12-input)'s rejection rule applies to every object a
profile reads and to the listing. A network error, an HTTP status of 408,
429 or 5xx, and an object that is not of its listed size are failures. [§1.5](#15-listing-a-store)
says which listing responses reject the input.

### 1.5 Listing a store

**Local directories.** A directory is listed by walking it: its objects are
its regular files, at any depth, with keys the relative paths joined by `/`
and sizes the file sizes. Symbolic links and files whose names are not
valid UTF-8 are not objects. `P` is empty.

**Registered stores.** A store read with an object store the application provides
([§1.2](#12-input)) is listed with that store's listing of the objects under `U`'s path in
it, by whole path segments: its objects are the listed objects, with their listed paths as keys
and listed sizes. `P` is that path followed by `/`, or empty when `U` is the store's root.

**Hub repositories.** A repository of the Hugging Face Hub, at a revision,
is listed with the Hub's API, not with S3's. The Hub's **endpoint** `E` is
`https://huggingface.co`, unless the application gives another, such as a
mirror or a test server (as `huggingface_hub`'s `HF_ENDPOINT` does, which
this repository's Python implementation and command lines read, without a
trailing `/`; the browser code takes it as an option): an `http` or `https`
URL with an authority without userinfo, no query or fragment, and a path
that is empty or does not end in `/` (an endpoint given that is not one is
the application's error: a failure, not a rejection). `U` is a **Hub store** when its scheme
and authority are `E`'s, compared without regard to case, and its path
starts with `E`'s path followed by `/`. The rest of the path, `R`, MUST be

- `<owner>/<repo>/tree/<rev>/` or `<owner>/<repo>/tree/<rev>/<dir>/`, a
  model repository, or
- the same after `datasets/`, a dataset repository,

where `<owner>` and `<repo>` are names (one or more of `A`–`Z`, `a`–`z`,
`0`–`9`, `-`, `_` and `.`, but neither `.` nor `..`), `<rev>` is a nonempty
segment and `<dir>` is one or more nonempty segments separated by `/`;
otherwise the input is rejected. So `https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017/tree/main/`
is a Hub store, and `https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017/`
(no revision) and `https://huggingface.co/spaces/o/r/tree/main/` (a Space)
are rejected. The **revision** `r` is `<rev>` percent-decoded, and the
**directory** `D` is `<dir>` percent-decoded followed by `/` (or empty when
there is no `<dir>`); both MUST be valid UTF-8, and `D` MUST NOT contain a
segment `.` or `..`, or the input is rejected. A branch whose name holds a
`/` is written with `%2F` (`tree/refs%2Fpr%2F1/` is the revision
`refs/pr/1`). `P` is `D`. `A` is `E` followed by `/api/models/` or, for a
dataset repository, `/api/datasets/`, then `<owner>/<repo>`.

(The trailing `/` is not added: a zarrifier does not normalize `U`
([§1.2](#12-input)), and the Hub's pages give their tree URLs without it. A
URL that would be a Hub store if it ended in `/`, and that is therefore a
file input, is rejected without being read, since it names a web page that no
profile reads. A single file of a repository is a file input at its
`resolve` URL, `E/<owner>/<repo>/resolve/<rev>/<path>`.)

**Resolving the revision.** The first request is a `GET` of `A`, then
`/revision/`, `enc(r)` and `?expand%5B%5D=sha&expand%5B%5D=gated`. Its body,
read as a JSON document by [§1.6](#16-json-documents), MUST be an object whose member `sha` is
a string of 40 lowercase hex digits, the **commit** `C`, and whose member
`gated`, if present, is `false`; otherwise the input is rejected (a gated
repository answers its files' reads only to an account that accepted its
terms). Every later request names `C`, not `r`, so that the listing and
every read see the same files however the branch moves, and two inputs that
name the same commit, by a branch, a tag or the commit itself, give the
same output. The store's base ([§1.4](#14-store-inputs)) is `E`, then `/datasets/` for a
dataset repository or `/` for a model, then `<owner>/<repo>/resolve/`, `C`,
`/`, and `D` encoded as [§1.4](#14-store-inputs) encodes a key: for example
`https://huggingface.co/datasets/o/r/resolve/715e1970c7099cae22fe672020acb6b706121385/a.zarr/`.
The Hub answers a file's URL with a redirect to a server that answers range
requests; both send `Access-Control-Allow-Origin` (for a browser's reads), as
the API does.

**Listing a Hub store.** The next request is a `GET` of `A`, then `/tree/`,
`C`, then `/` and `D` without its last `/` encoded as a key (when `D` is not
empty), then `?recursive=true`. Each later request is a `GET` of the
previous response's **next link**, and the listing is complete after a
response with none. A response's `Link` headers (several are read as one,
joined by `,`) MUST be a list of links separated by `,` and optional `S`,
each `<`, a URI reference without `>`, `>`, then any number of parameters
`;`, optional `S`, a name (letters, digits and `-`), `=` and a value (one or
more characters other than `S`, `;`, `,` and `"`, or a quoted string: `"`, any
characters other than `"`, `"`), with optional `S` around each `;` and `=`.
A link is a next link when it has a parameter `rel` (in any case) whose value,
split at `S`, holds `next` (in any case); a response has at most one, and its
URI reference, resolved against the URL that answered (after redirects), MUST have `E`'s scheme
and authority (compared without regard to case). A response with no `Link`
header has no next link. A `Link` header that is not such a list, a second
next link, and a next link elsewhere reject the input. Each response is
then:

- status 200: its body is parsed as below;
- status 408 or 429, any 5xx status, or no response: a failure;
- any other status: the input is rejected. The Hub answers 401 for a
  repository that does not exist and for a private one (the reader does not
  authenticate), and 404 for a revision or a directory it does not have.

These statuses apply to the revision's request too. A body is read as a
JSON document by [§1.6](#16-json-documents) and MUST be an array of objects, each with a
member `type` that is the string `file` or `directory` and a member `path`
that is a string (with no lone surrogate escape) starting with `D` and longer than `D`; a `file`'s member
`size` MUST be an integer from 0 to 2^53 − 1. A `file` lists an object whose
key is its `path` and whose size is its `size` (the file's own size, even
when the repository stores it with LFS or Xet); a `directory` lists nothing,
since the store's directories follow from its keys ([§1.4](#14-store-inputs)). Other members
are not read. A key listed twice, in one response or two, rejects the input,
and so do a next link that an earlier request of the same listing requested
and a response with a next link whose body is an empty array.

For example, `https://huggingface.co/deepseek-ai/DeepSeek-V4.1-Flash-1017/tree/main/`
resolves `main` with
`https://huggingface.co/api/models/deepseek-ai/DeepSeek-V4.1-Flash-1017/revision/main?expand%5B%5D=sha&expand%5B%5D=gated`
and is listed from
`https://huggingface.co/api/models/deepseek-ai/DeepSeek-V4.1-Flash-1017/tree/1bae0e1088993b9b82de08f59de5be5a34e42170?recursive=true`
(83 files, 48 of them `.safetensors`). Its root has none of the keys that
choose a profile ([§1.4](#14-store-inputs)), so it is rejected there.

**HTTP stores** other than Hub stores are listed with the Amazon S3
`ListObjectsV2` operation,
which S3 and S3-compatible servers answer anonymously for public buckets.
The listing endpoint and the key prefix `P` come from `U`:

- Let `host` be `U`'s host in lower case. `U` is **virtual-hosted** if
  `host` ends in `.amazonaws.com` and, of its labels (the parts between
  `.`), one that is not the first is `s3` or starts with `s3-`. For example
  `janelia-cosem-datasets.s3.amazonaws.com` and
  `bucket.s3.us-east-1.amazonaws.com` are virtual-hosted, while
  `s3.amazonaws.com`, `s3.us-east-1.amazonaws.com` and every other host
  (such as `127.0.0.1` or `storage.googleapis.com`) are **path-style**.
  (A bucket name with a label `s3` or `s3-…` in a path-style URL is
  therefore read as virtual-hosted; buckets so named are not supported.)
- Virtual-hosted: the **endpoint** is `U`'s scheme and authority followed
  by `/`, and the **prefix path** is `U`'s path without its first `/`.
- Path-style: `U`'s path is `/b/r`, where the **bucket** `b` is a nonempty
  segment and `r` is the rest (possibly empty). A path of `/` alone rejects
  the input. The endpoint is `U`'s scheme and authority followed by `/b/`,
  and the prefix path is `r`.
- `P` is the prefix path percent-decoded to bytes, which MUST be valid
  UTF-8 (otherwise the input is rejected). It ends in `/` unless it is
  empty.

For example, `https://janelia-cosem-datasets.s3.amazonaws.com/jrc_hela-2/jrc_hela-2.n5/em/`
has the endpoint `https://janelia-cosem-datasets.s3.amazonaws.com/` and
`P = jrc_hela-2/jrc_hela-2.n5/em/`; the same store as
`https://s3.amazonaws.com/janelia-cosem-datasets/jrc_hela-2/jrc_hela-2.n5/em/`
has the endpoint `https://s3.amazonaws.com/janelia-cosem-datasets/`.

**Requests.** The first request is a `GET` of the endpoint followed by
`?list-type=2&prefix=` and `enc(P)`; each later one appends
`&continuation-token=` and `enc(T)`, where `T` is the previous response's
continuation token. `enc` writes the UTF-8 bytes of its argument with every
byte that is not an unreserved character written as `%` and two uppercase
hex digits. Redirects are followed. A response is then:

- status 200: its body is parsed as below; a body that is not a listing
  rejects the input;
- status 408 or 429, any 5xx status, or no response: a failure;
- any other status: the input is rejected. (A plain web server, which has
  no listing operation, answers with 404 or 403, or with 200 and an HTML
  page, and its store inputs are therefore rejected.)

**Listing bodies.** A body MUST be UTF-8 (a byte sequence that is not
UTF-8 rejects the input; a byte order mark is not allowed) in the following
subset of XML 1.0, where `S` is whitespace ([§1.3](#13-arithmetic)):

- The document is optional `S`, an optional XML declaration (`<?xml`
  followed by `S` and then any text up to the first `?>`), then any mix of
  `S` and comments, one element, and any mix of `S` and comments. A comment
  is `<!--`, then any text not containing `--`, then `-->`.
- An element is `<N`, attributes, optional `S`, then either `/>` (empty) or
  `>`, its content and `</N` with the same name, optional `S` and `>`. A
  name `N` is a letter (`A`–`Z`, `a`–`z`), `_` or `:`, followed by letters,
  ASCII digits, `_`, `:`, `.` and `-`.
- An attribute is `S`, a name, optional `S`, `=`, optional `S`, and a value
  in `"` or `'` quotes holding character data and references but not `<` or
  its quote. Attributes are not otherwise read (namespaces are not
  processed; names compare as written).
- Content is any sequence of character data (text not containing `<` or
  `&`, nor the sequence `]]>`), references, comments and elements.
- Elements MUST NOT nest more than 256 deep (the root element is at depth
  1, its children at 2): a deeper document is rejected, as the JSON reader
  rejects deep nesting ([§1.6](#16-json-documents)).
- A reference is `&lt;`, `&gt;`, `&amp;`, `&quot;`, `&apos;` (standing for
  `<`, `>`, `&`, `"`, `'`), or `&#` and decimal ASCII digits, or `&#x` and
  hex digits (either case), then `;`, standing for that code point.
- Every character, written or referenced, MUST be an XML `Char`: U+0009,
  U+000A, U+000D, U+0020–U+D7FF, U+E000–U+FFFD or U+10000–U+10FFFF.
- Nothing else is allowed: no CDATA sections, document type declarations
  or processing instructions other than the declaration. Line ends are
  not normalized.

An element's **text** is its character data and references, in order,
with references replaced by what they stand for; it is only taken of an
element whose content has no element. The body is a **listing** when:

- the element is named `ListBucketResult`;
- of its child elements, exactly one is named `IsTruncated`, whose text is
  `true` or `false`; at most one is named `NextContinuationToken`, and if
  `IsTruncated` is `true` there is one, with nonempty text, which is the
  continuation token `T`, and at least one child is named `Contents`;
  every child named `Contents` has exactly one
  child `Key` and exactly one child `Size`, neither of which has a child
  element; other children, at any depth, are not read;
- each `Contents`' `Size` text is one or more ASCII digits, of value at
  most 2^53 − 1, and its `Key` text starts with `P`.

Each `Contents` lists an object: its key is the `Key` text and its size the
`Size` value. The listing is complete after a response whose `IsTruncated`
is `false`. A key listed twice, in one response or two, rejects the input,
and so does a continuation token that an earlier response of the same
listing gave. (Each response but the last then lists at least one new key,
so a server that repeats a page, or sends empty pages, rejects the input
instead of being followed forever.)
(The order of the listed keys is not checked: the output's order comes from
[§1.4](#14-store-inputs).)

### 1.6 JSON documents

The metadata documents of a store (N5's `attributes.json`, Zarr's
`.zarray`, `.zgroup` and `.zattrs`) are read as JSON, with these rules:

- The object MUST be at most 16777216 (2^24) bytes, or the limit `json_bytes` a caller sets
  ([§1.10](#110-limits)). Its bytes MUST be UTF-8
  and MUST NOT start with a byte order mark (`EF BB BF`).
- The text MUST be one JSON value as RFC 8259 defines it (whitespace is
  space, tab, LF and CR). There are no other literals: `NaN`, `Infinity`,
  comments and trailing commas reject the input. Arrays and objects MUST
  NOT nest more than 256 deep (a top-level object is depth 1), or the limit `json_depth` a caller
  sets. Past either limit, the input is refused as [§1.10](#110-limits) says, naming it. A document
  that a profile leaves out where it cannot be read, in place of rejecting the input (a node's below
  the root, say), is left out past 2^24 bytes or 256 levels whatever limits a caller sets, so that
  raising them leaves out no other document; one within those but past a lower limit the caller set
  is refused, naming it. These limits hold for the document as the store has it: refkv's own text
  of a document it read within them (its numbers written again), read back to present it, is held
  to no bound on its bytes, and to its levels only as the document was.
- Every number is converted to binary64 by correct rounding ([§1.3](#13-arithmetic)), and a
  number whose value is then infinite rejects the input. A value that this
  document calls an **integer** is a number whose binary64 value is
  integral and at most 2^53 − 1 in magnitude (so `64`, `64.0` and `6.4e1`
  are the same integer); a larger magnitude is not an integer.
- When an object has a member name more than once, the last member with
  that name is used, and the others are ignored.
- A string escape for a lone surrogate (such as `"\ud800"`) is kept as
  that code unit.

A JSON value that this document copies into the output (attributes) is
copied as these rules read it, except that a number written as an integer
(no fraction or exponent) is copied exactly, every digit, even beyond
2^53 − 1; any other number is its binary64 value. [§1.1](#11-output-and-equivalence) compares them the
same way: an integer literal by its exact value, any other number by its
binary64 value.

### 1.7 Named inputs and layouts

A zarrifier MAY be told, with its input, the input's profile, and the layouts its output
holds, or a plugin layout in their place. None changes a profile's rules: naming a profile changes
which profile reads the input, and the first two do not change what it writes for a layout.

- **A named profile.** The input is read by the named profile without the test that would
  otherwise choose one: a file's signature or detector ([§1.2](#12-input)) or a store's root keys
  ([§1.4](#14-store-inputs)). An input that is not the profile's format is rejected by the
  profile's own rules. A profile whose registry entry names another as its `chosen_by` is a
  **specialization** of that other, its **container**: it reads a kind of the container's inputs.
  An input named as a container's profile is read as the container's format alone, whichever
  specialization would read it otherwise: a file named as `hdf5` is read as HDF5 when it is an
  Imaris file too, one named as `tiff` as TIFF when NDPI's detector would match it, and a store
  named as `zarr2` as Zarr v2 when it holds OME-NGFF 0.4 metadata. An input named as a
  specialization's profile is rejected unless that profile finds its kind in the input: a file
  named as `ndpi` unless NDPI's detector matches it, and a store named as `ome-zarr`, which is
  read as Zarr v2, unless that profile finds OME-NGFF 0.4 metadata at its root. Naming changes
  nothing for an input whose profile is not named: the tests of [§1.2](#12-input) and
  [§1.4](#14-store-inputs) choose its profile, a specialization's where they choose one. A named store
  input's URL need not end in `/`: the zarrifier appends one when it does not.
- **Layouts.** The image layout ([§2](#2-the-zarr-layout)) is the hierarchy's root and is
  always written. A format's dataset layout ([conventions §9](conventions.md#9-dataset-layouts))
  is written unless the zarrifier is told to leave it out: the output then has no
  dataset node, and its root's property no `layouts` member
  ([conventions §2](conventions.md#2-attributes)). A zarrifier told to write a dataset
  layout for a format that has none rejects the request.
- **A plugin layout.** A zarrifier MAY be told a plugin's layout, by its name and options,
  in place of the layouts above, for a file input ([spec/layout.md](layout.md)). Its output is
  then the plugin's, built from the output the profile writes with every layout the format has
  (the base), and the sentences above that the image layout is always written, and that a
  layout request changes nothing in what the profile writes, hold for an output without a
  plugin. A layout request refused for an input ([spec/layout.md §6](layout.md#6-errors)) is not
  a change to what the profile accepts. An implementation that cannot load plugins (the browser
  one, the Rust CLI) conforms without them, and refuses a plugin's name.

Two outputs of one input are equivalent ([§1.1](#11-output-and-equivalence)) when their
zarrifiers wrote the same layouts, or the same plugin layout with the same options from the same
base.

### 1.8 Files read as stores

The profiles of this table are chosen by a file input's signature ([§1.2](#12-input)), and read the
file and the files beside it (a slide's tile files, a detached header's data file, a GRIB file's index
files, a project's documents and LOFs) as a store ([§1.4](#14-store-inputs)).

<!-- profiles:beside-table -->
The table is rendered from the registry, [formats/](../formats/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/zarrify.html#18-files-read-as-stores).
<!-- /profiles -->

Such a **file read as a store** is read as follows; the profile's
document says which keys it probes and how it reads each object, under the rules of
[§1.9](#19-sources-beside-the-input); its sources are numbered as [§1.2](#12-input) says.

- **The store URL and the key.** `U` MUST have no query and no fragment component, or the
  input is rejected (`<format> input <U> has a query or a fragment`). The **store URL** is `U`
  up to and including its last `/`, and the **named file's key** is the rest, percent-decoded,
  which MUST be nonempty and hold no `/`, or the input is rejected (`<format> input <U> names
  no file`). An implementation that reads a local file uses the URL its directory will be
  served from, which MUST be a store URL that [§1.4](#14-store-inputs) accepts; given a bare
  file name and no URL, it records the empty store URL, so that the object URLs name the files
  relative to the archive.
- **Probing.** The store is not listed (a plain web server cannot list a directory). Its
  objects are the named file and the objects the profile **probes** for, by key: an object
  exists when its URL can be read (a local file that exists; an HTTP response that is not 404),
  and is absent when it cannot (a missing file; HTTP 404). Any other error is a failure. An
  object is read in ranges, with HTTP range requests, and a response that is not of the
  requested length is a failure.
- **Sources.** The output's `url` sources are the object URLs
  ([§1.4](#14-store-inputs), **Object URLs**) of the objects its references use, each with a
  `size` pin, in order of first use ([§1.2](#12-input)), followed by its data sources. Source 0
  need not be the named file.
- **`source.url`** ([§2](#2-the-zarr-layout)) is the named file's object URL, the store URL
  followed by the key encoded as [§1.4](#14-store-inputs) says. It is not `U` as given when
  `U` encodes the key otherwise (`%7E` for `~`, or lowercase hex digits).
- **The source's bytes** are a store's ([conventions §8](conventions.md#8-the-sources-bytes)):
  each of its objects (the named file, and every file it found) that is not empty and that no other
  entry references whole is referenced at `refkv_source/objects/<k>`, a file the profile never reads
  among them, and an empty one's key is in `refkv_source`'s `empty`.
- **Rejection.** [§1.4](#14-store-inputs)'s rejection and failure rules apply to every object
  read, and [§1.2](#12-input)'s **References stay in the file** to every range, within its
  object.

### 1.9 Sources beside the input

A **sibling** is an object of a file read as a store ([§1.8](#18-files-read-as-stores)) other than
the named file: a slide's tile file, a detached header's data file, a part of a split image. Every
profile that reads siblings follows this section, and its document gives the **sibling table**
below. A store input ([§1.4](#14-store-inputs)) has no siblings, since a listing finds its objects,
but its profile follows **Pins**, **Identity** and **Bounds** for the objects one object names.

**When an input is read as a store.** A profile says which of two forms it has, as the table of
[§1.8](#18-files-read-as-stores) lists:

- **Always:** every input is a file read as a store, even when the named file is the only object.
- **On demand:** an input whose bytes name no sibling is a file input ([§1.2](#12-input)): source 0
  is `U`, and its bytes are `refkv_source/file`. An input that names one is a file read as a store. So a file
  that names only itself, such as an OME-TIFF whose `TiffData` elements give its own file name, has
  the output it would have had if it named none. A zarrifier MAY read the named file again when it
  finds a sibling: requests are not part of the output.

**Naming.** A profile gets a sibling's key in one of two ways:

- **Derived:** a rule on the named file's key, or on a value it holds, gives the key:
  `_<base>_/stack<id>/frame_t.ets` for a VSI stack, `<base>(<p>).czi` for part `p` of a CZI. A
  derived name is not checked further, since its pieces are the key's own and values the rule
  writes in decimal, but the rule MUST NOT copy other text from the file into a key.
- **Written:** the file holds the name as text: NRRD's `data file`, OME-TIFF's `FileName`, LIF's
  `File`. A written name becomes a key by these steps, whose rejection message is the profile's
  (NRRD's: `the data file "<name>" is not a path below the header's directory`):

  1. It MUST be valid UTF-8 (the profile says how the format's text decodes to it), at most 1024
     bytes long.
  2. A profile whose format percent-encodes says so, and its names are percent-decoded once; one
     whose format writes paths on Windows says so, and its names then have each `\` replaced by
     `/`. So LIF's `..%5Cseries010.lof` is `../series010.lof`. No other rewriting takes place, and
     case is kept (but see **Case**, below).
  3. It MUST NOT start with `/`, hold a `\`, a `:` (a Windows path, a drive, a URL's scheme) or a
     NUL (which no local file's name can hold, nor the bytes a `file:` URI's path decodes to,
     [spec/refkv.md §5](refkv.md#5-source-table)), or have an empty segment (the parts between `/`).
     So it can name no other host and no absolute path, and no host is asked for a name with a NUL.
  4. It is relative to the directory of the file that holds it. Starting from that directory's
     segments below the store URL (none, for the named file), a segment `.` is dropped, and any
     other is appended. A segment `..` removes the last one, and the name is rejected when none is
     left to remove, or when the profile does not allow `..`; the profile allows it only when its
     format's writers use it. The result MUST have a segment. Those segments, joined by `/`, are
     the **key**.

Every sibling is therefore below the store URL: the object URL
([§1.4](#14-store-inputs), **Object URLs**) of its key, under the same reader policy
([spec/refkv.md §6.7](refkv.md#67-reader-policy)) as the named file. Nothing a file writes can make a
zarrifier or a reader fetch from elsewhere. A file that names a sibling in a parent directory of the
named file is rejected, and the input to give is the file at the top of the set.

A local file system can lead elsewhere by itself, through a symbolic link or a Windows junction. So a
zarrifier reading a local directory MUST find a key absent, and list no directory for **Case**, when
its file or directory, links followed, is not below the named file's directory, links followed. A
link that stays below that directory is followed. A hard link cannot be told from the file it names.

**Case.** A file written on a case-insensitive file system can name a sibling in another case than
the file has: LAS X writes `metadata/series010.xlif` for the file `Metadata/Series010.xlif`. A profile
whose format's writers do this says so, and for it a host that can list the store's directories
(a local directory, or a store [§1.5](#15-listing-a-store) lists) resolves a key it finds absent, one
segment at a time: the entry of the directory equal to the segment, else the only one equal to it
ignoring case (by Unicode's simple case folding). The found key, not the written one, is the object's
key, in the output and in its URL. Two such entries reject the input: `the <noun> "<key>" matches
both "<a>" and "<b>"`. A host that cannot list (a plain web server) finds such a sibling absent, and
the input is rejected as **Probing** says. This listing is the only one a file input is ever read
with.

**Probing.** A key is probed as [§1.8](#18-files-read-as-stores) says, and only when the input's own
bytes call for it, for two reasons: a probe costs a request, and a browser cannot tell a 404 without
CORS headers from a network failure, so asking for a file that is not there can fail the run.

- A sibling the file names is **required**, and when it is absent the input is rejected: `the
  <noun> "<key>" does not exist`. The exception is a format in which a name may dangle, as an HDF5
  external link may: its profile says so, and records such a name, and one a written name's steps
  reject, in place of presenting it, with nothing fetched.
- A sibling a rule only suggests is **optional**, and the profile says what its absence means, and
  when a found one ends the search: a VSI stack's second candidate is not probed once the first is
  found, and GRIB's index files are optional.
- A family of numbered siblings is probed up to the highest number the file names. A format may
  record no such number, as CZI records none; its profile then probes the family only when the
  named file shows that it is incomplete, says how it shows that, and stops at the first absent
  member. So a complete file costs no probe.
- An input that names the wrong member of a set is rejected and its message names the right one,
  where the file records which that is: `name(1).czi is part 1 of the file name.czi: zarrify that
  one`.

**Sources and order.** Each sibling a reference uses is a `url` source
([§1.8](#18-files-read-as-stores), **Sources**), and the named file is one only when a reference
uses it. The order of the sources is a function of the bytes alone, never of when a probe or a read
completed. Every profile uses the order of **first use** ([§1.2](#12-input)): walk the
output's reference entries in the order of their keys, and number each object as it first
appears. A plugin's output ([spec/layout.md](layout.md)) is numbered by the same rule
([spec/layout.md §4](layout.md#4-sealing-the-output)): it is sealed as an output without a plugin is.

**Pins.** A sibling, like every object of a file read as a store, is pinned with a `size` pin, its
size ([§1.8](#18-files-read-as-stores), **Sources**); it has no `etag` pin, which only a file
input's source 0 has ([§1.2](#12-input)). Every
sibling is an object of the store, at its key, and its bytes are referenced as
[conventions §8](conventions.md#8-the-sources-bytes) says: so the output records every sibling's
key, at `refkv_source/objects/<k>`, in `refkv_source`'s `empty`, or at a chunk that references it
whole.

**Identity.** The size pin pins the file a key named when the input was read, but does not say that
it was the right file. Where a format records which files belong together, the profile MUST
read that record from each sibling and reject one that does not match, `the <noun> "<key>" is not
part of this <set>`, rather than present another file's bytes as this image. CZI's `PrimaryFileGuid`
and `FilePart` are such a record, as are, in the files one of its writers makes, each attachment
entry's `FilePart` and the document named in the XML ([czi.md §7.9](../formats/czi/spec.md#79-several-files)),
and so is an OME-TIFF's `UUID` beside the `UUID` of the file it
names, when that file holds an OME-XML document. Where a format records none (a NIfTI pair, NRRD's
data file, an HDF5 external file), the profile says so, and checks what it can: that every range
lies within its object.

**Bounds.** Whoever writes a small file chooses what it names, so these hold before anything is
read of what it named:

- **Files:** a run probes at most 2^16 distinct keys, the named file not counted, else `budget: the
  input names more than 65536 files (limit "files")`, a limit the caller sets ([§1.10](#110-limits)). A key already known is not probed or read again, so a file
  that names itself or an earlier file adds nothing, and that also ends a cycle of documents.
- **Depth:** documents that name documents (an XLEF that names an XLIF that names a LOF) go at most
  16 levels deep, the named file being level 1, else `budget: documents name documents more than 16
  levels deep (limit "lif.max_depth")`, a limit of the profile's that the caller sets.
- **Reads:** the budget of a store run holds, each object found adding to it as a listed one does. A profile reads from a sibling only the ranges its
  document gives, and a document it reads whole has a size limit of its own.
- **References** stay within their objects: every reference's `offset + length` is at most the
  `size` its object's pin records ([§1.2](#12-input), **References stay in the file**).

**Scope.** The **scope** of an input is the part of the store URL's directory a zarrifier may read
besides the named file. The application gives it, as files and directories at or below the store
URL, each a key, or a directory's key followed by `/` (every key below it). By default it is the
whole directory, so every key the naming steps give is in it. An application gives a narrower one
when the input is untrusted and its directory holds files it must not reach (a server that keeps
every user's uploads in one directory); a scope of no key reads the named file alone. A key is in
the scope when it is one of its keys or below one of its directories, compared as written.

A zarrifier probes no key outside the scope, and lists no directory for **Case** to resolve one. The
profile's optional sibling (one whose absence means only that the named file has none, as GRIB's
index files) outside it is absent, without a request. Any other key outside it rejects the input
before anything else of the batch is read: `out of scope: the input names the file "<key>"`, the key
as the naming steps give it. So does a key **Case** finds outside the scope, naming the found key. A
name that may dangle, such as an HDF5 external link's, is rejected too: recorded in place, it would
say that the link names no file when it may name one. A store input has no scope, its objects being
the ones its listing gives.

**The sibling table.** A profile's document says, for its siblings:

| what | it says |
|---|---|
| form | always or on demand |
| names | each key's rule, derived or written, with the steps a written name takes (`\`, percent-decoding, `..`, **Case**) |
| probes | which keys, in which batches; required or optional; what is recorded for a name that dangles; when a family ends |
| identity | what is checked in each sibling and the rejection's message, or that the format records nothing |
| order | first use ([§1.2](#12-input)), and what it makes source 0 or 1 when the document names it |
| reads | the ranges read of each sibling |

### 1.10 Limits

Every limit of refkv's budget has a name, and a caller may set any of them in place of its default,
for a file or a store alike (Python's `limits={"rows": 2**30}` on `zarrify`, `zarrify_store`,
`read`, `read_source`, `RefkvParser` and the runs; `refkv zarrify --limit rows=1073741824`). The
Rust CLI and the browser binding read with the defaults for now.

**What is a limit.** A bound is a limit of the budget when an input that its format's own
specification allows can pass it: it bounds what refkv spends on the input, the bytes it reads or
holds, the structures, records or documents it counts, how deep it recurses, how many rounds of
reads it makes. A bound that the format's own specification or ecosystem sets (FITS's 999 axes, a
JPEG 2000 codestream's 32 decomposition levels, a 32-bit field's range, CZI's int32 extents) is no
limit: an input past it is invalid, a plain rejection that no caller raises. A setting that changes
only how refkv reads (the bytes of a first read, a window's size) is neither.

refkv's own limits have plain names:

| name | what it counts | default, for a source of `Z` bytes (a store: `o` objects of `Z` bytes in all) |
|---|---|---|
| `records` | the IR's structures, a repeated one once ([§1.2](#12-input), **Budgets**) | `2^22 + floor(Z / 4)` (`+ 4 × o`) |
| `elements` | the IR's structures, each repeat counted | `2^30 + Z` (a store: `2^30 + floor(Z / 4) + 4 × o`) |
| `descriptions` | the stored arrays' descriptions' entries ([stored-array.md §6](stored-array.md#6-in-the-ir), **Limits**) | `2^22 + floor(Z / 4)` (`+ 4 × o`) |
| `rows` | the chunk map's entries (the same section) | `2^22 + 4 × Z` (`+ 4 × o`) |
| `objects` | a store's objects, listed or found | `2^24` |
| `references` | the references an output's projection makes | `2^22 + 4 × Z` |
| `repeats` | the references a projection makes as exact repeats of one | `2^20` |
| `manifest` | the manifest's bytes beyond the chunk map's ([stored-array.md §4.3](stored-array.md#43-the-manifest)), which a host asks an IR for | `2^26 + 16 × Z` |
| `arrays` | the arrays table's bytes ([stored-array.md §4.4](stored-array.md#44-the-arrays-table)), which a host asks an IR for | `2^26 + 16 × Z` |
| `files` | the files a run probes beside the named one ([§1.9](#19-sources-beside-the-input), **Bounds**) | `2^16` |
| `requests` | a run's requests, those choosing its profile made included ([§1.2](#12-input), [§1.4](#14-store-inputs)) | a file: `2^20 + floor(Z / 64)`; a store: `2^20 + 4 × o` |
| `bytes_read` | the bytes those requests read | `2^24 + 2 × Z` |
| `json_bytes` | the bytes of a JSON document a store's profile reads ([§1.6](#16-json-documents)) | `2^24` |
| `json_depth` | how deep the arrays and objects of such a document nest | `256` |

A format's limits have its profile's name before theirs, `<profile>.<name>` (`tiff.max_ifds`,
`hdf5.walk_depth`, `lif.max_depth`). Each is a limit of the profile's source model that the model's
`budgets` names, with what it bounds (`rust/refkv-core/src/formats/<m>/schema.json`), and each
format's document gives its own, with their defaults, where it states its limits. Python's
`refkv._core.LIMITS` lists every name, refkv's own first.

A format may raise a default of refkv's for its own sources where its profile needs more (ND2's
`records` by what its decode limits allow); a limit the caller sets is that value, raised by
nothing.

A limit is a whole number from 0 to 2^64 − 1; a name refkv has not is refused before anything is
read, by refkv's own names and the rule a profile's follow (`no limit "x": refkv's own limits are
records, elements, …, and a profile's are named after it, <profile>.<name>`), or for a name with a
profile's before it, by that profile: that no profile of that name has limits, that the profile has
none, or its own limits. The message ends with up to three of the limits closest to the name, the
profile's own first (`; did you mean "rows"?`). A store's limits the caller sets do not grow as it
lists its objects; their defaults do.

An input that passes a limit is rejected, a budget error naming it: `budget: <what> (limit
"<name>")`, Python's `refkv.errors.BudgetExceeded` (a `Rejected`, its `limit` the name). `<what>` is
the text the format's document gives; where it states the limit, it states the limit in force, in
decimal and exactly, past 2^53 too: the caller's value, or else the default (`budget: more than 16777216 objects (limit
"objects")` at the default, `budget: more than 1000 objects (limit "objects")` with `objects` set to
1000). A limit set below what the run has already spent when the caller sets it (the IR's root is
spent first) is passed at once. A limit is held to exactly: what an input counts is compared with
the caller's value as it is, not rounded.

No limit changes the output of an input within it: refkv describes an input in full or rejects it,
and never leaves out an array, a row or an object to stay within one, so an input read with a limit
raised past what it needs has the output it has with no limit in the way. Raising a limit lets refkv
use the memory and time it bounds; a host that reads untrusted inputs keeps the defaults. A limit on
how deep an input nests (`json_depth`, `vsi.max_depth`, `dicom.max_depth`, `nd2.lv_depth`,
`safe.max_xml_depth`) bounds that depth alone in a native build: an input as deep as a raised one
allows is read, described and written as a shallow one is, using memory as it deepens. The wasm32
module reads within its own stack, which a raised limit does not grow.

**Bounds read around.** A few bounds mark a part of the description unread, or leave a node out,
in place of refusing the source (an HDF5 dataset of strings or references past 2^20 strings or
2^26 bytes, a Zarr store's documents below its root that its format's document says it leaves
out past 2^24 bytes or 256 levels, an HDF5 store's linked file whose hierarchy is not presented within
the default limits, which is not followed, and the other bounds a format's document says it reads
around); the output rejects such a part only where it presents it. Each is a fixed bound, the default of the limit beside it, whatever the caller's limits, so that
no limit changes how a source within it is described: a limit raised past it reads no further
there, and a part within it past a caller's lower limit refuses the source with that limit's budget
error when it is read.

## 2. The Zarr layout

A zarrifier's output presents its input as a Zarr hierarchy whose layout
is specified by the input format's **convention**, in
[conventions.md](conventions.md): the groups and arrays and their
metadata, the OME-NGFF metadata, and the attributes under the key
`refkv_zarrified`, including the translation of the input's header. The
profiles ([Profiles](#profiles)) specify how to read and check the input, and how each
chunk of that layout becomes a reference to the input's bytes; for the
layout itself they refer to the convention, which builds on what all
conventions share ([spec/conventions.md](conventions.md): [§1](conventions.md#1-conventions) the
conventions, [§2](conventions.md#2-attributes) their attributes, [§3](conventions.md#3-arrays) arrays, [§4](conventions.md#4-images) images, [§5](conventions.md#5-units) units, [§6](conventions.md#6-source-metadata-as-json) source
metadata as JSON).

A zarrifier MUST produce exactly the layout the input format's convention
specifies for the input, at the convention's version that the profile
states (for an output without a plugin layout, [§1.7](#17-named-inputs-and-layouts); a plugin's
output has the entries [spec/layout.md](layout.md) says), with:

- `source.url` ([conventions §2](conventions.md#2-attributes)) the input URL `U` as given ([§1.2](#12-input)): for a
  file input the URL of source 0, for a store input the store URL ([§1.4](#14-store-inputs)), but
  for a Hub store its base, which names the commit ([§1.5](#15-listing-a-store)), and for a file
  read as a store the named file's object URL ([§1.8](#18-files-read-as-stores));
- every chunk entry the convention says is present, with the reference the
  profile specifies, and no other chunk entry;
- the documents as JSON (`zarr.json`, compared by [§1.1](#11-output-and-equivalence)), and no other
  entries than those the profile names.

### 2.1 Virtual shards

A convention may make an array a **sharded** array (Zarr v3's
[`sharding_indexed` codec](https://zarr-specs.readthedocs.io/en/latest/v3/codecs/sharding-indexed/index.html)):
it gives the array's **inner chunks**, which are what an unsharded array's
chunks would be (their shape, their codecs, and each one's reference), and
the **shard shape** `K`, the inner chunks a shard holds along each axis. A
reader that reads a few inner chunks reads the shard's index and those
chunks' bytes, nothing else, and the store holds one key per shard: a
shard's index is bytes no source holds, which its reference carries as a
literal range ([spec/refkv.md §4.5](refkv.md#45-where-bytes-that-no-source-holds-go-informative)).
The array is then, with `c` the inner chunk shape, `D` its codecs, `S` the
array's shape and `G = ceil(S / c)` the inner grid (each per axis):

- **Its document.** As the unsharded array's
  ([conventions §3](conventions.md#3-arrays)), but for the chunk grid's
  chunk shape, `c × K` (the shard's), and the codecs, `[{"name":
  "sharding_indexed", "configuration": {"chunk_shape": c, "codecs": D,
  "index_codecs": [{"name": "bytes", "configuration": {"endian":
  "little"}}, {"name": "crc32c"}], "index_location": "end"}}]`.
- **Its shards.** The shard grid is `ceil(G / K)`; shard `s` holds the inner
  chunks `s × K + i` for each `i` of the `K` grid, those within `G` that the
  unsharded array has. Its key is the array's chunk key of `s`
  (`<path>/c/<s0>/<s1>/...`); a shard that holds no inner chunk has no
  entry.
- **A shard's reference** is its inner chunks' ranges, in row-major order of
  `i` (the last axis fastest), each inner chunk's ranges as the unsharded
  array's reference to it has them (an inner chunk the profile copies is one
  literal range of its bytes), then one literal range of the **index**:
  for each `i` in that order, two 8-byte little-endian integers, the offset
  in the shard of the inner chunk's first byte and its length, or
  `(2^64 − 1, 2^64 − 1)` for an inner chunk the shard does not hold; then
  the CRC-32C ([spec/refkv.md §4.2](refkv.md#42-range)) of those entries,
  4 bytes little-endian, as the `crc32c` codec writes it.
- **Joined ranges.** Where an inner chunk's first range is a source range
  that starts where the range before it (the previous inner chunk's last)
  ends, in the same source, the two are one range: inner chunks that lie
  one after another in the source, laid out in its order, are one range.
  A zarrifier that records checksums ([§1.2](#12-input)) does not join them:
  a range with a checksum is read whole, and a joined range would make a
  reader of one inner chunk read its neighbors.

<a id="type-shardedarray"></a>**`ShardedArray`**, a sharded array's `zarr.json`: the
unsharded array's (its format's `ArrayDocument`, in its document's section **Arrays**:
[conventions §3](conventions.md#3-arrays) lists them) but for these members:

| member | type | presence | value |
|---|---|---|---|
| `chunk_grid` | object | required | `{"name": "regular", "configuration": {"chunk_shape": c × K}}`, the shard's shape |
| `codecs` | array of object | required | `[{"name": "sharding_indexed", "configuration": X}]`, `X` a [`ShardingConfiguration`](#type-shardingconfiguration) |

<a id="type-shardingconfiguration"></a>**`ShardingConfiguration`**:

| member | type | presence | value |
|---|---|---|---|
| `chunk_shape` | array of integer | required | `c`, the inner chunk shape |
| `codecs` | array of object | required | `D`, the inner chunks' codecs |
| `index_codecs` | array of object | required | `[{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "crc32c"}]` |
| `index_location` | string | required | `"end"` |

<a id="type-shard"></a>**`Shard`**, a shard's reference, at `<path>/c/<s0>/<s1>/...`:

| part | range | presence | value |
|---|---|---|---|
| inner chunk `s × K + i`, for each `i` of the `K` grid in row-major order | the inner chunk's ranges | optional | present for each inner chunk the unsharded array has; its ranges as the unsharded array's reference has them (an inner chunk the profile copies is one literal range of its bytes); a source range that starts where the range before it ends, in the same source, is joined to it, unless the zarrifier records checksums (**Joined ranges**) |
| the index | literal | required | for each `i` in that order, the offset in the shard of the inner chunk's first byte and its length, two 8-byte little-endian integers, or `(2^64 − 1, 2^64 − 1)` for an inner chunk the shard does not hold; then the CRC-32C of those entries, 4 bytes little-endian |

The offsets and lengths in the index are those of the inner chunks'
bytes, whichever ranges they are in. A profile chooses `K` so that a
shard's payload ([§1.2](#12-input)) stays within the 65519 bytes past which
the input is rejected: an inner chunk costs its ranges and 16 bytes of index,
an inner chunk a shard does not hold 16 bytes, and a shard 4 bytes of
CRC-32C. An inner chunk the profile copies is a literal range of all its
bytes, so a profile shards an array only where its copied inner chunks fit
in their shards' payloads. Only file profiles shard (store profiles' arrays are not sharded).

Sharding sets how many keys an array has, and what a reader of a few inner chunks costs. It does not
set how a reader asks for many (informative). zarr-python reads a shard of which it wants every inner
chunk as one value, and fetches the inner chunks it wants of another together, so a whole plane is one
request where the inner chunks meet. zarrita and Neuroglancer read each inner chunk apart, so they ask
their store for as many values as an unsharded array of the inner chunks (zarrita's, plus one for the
index). A store that merges reads in progress ([refkv §6.3](refkv.md#63-resolving-a-reference)) merges
those as it merges the reads of separate chunks, so what reaches the source depends on that store, and
hardly on the shards.

## Profiles

Each profile is Part 2 of its format's document, `<name>/spec.md` in
[formats/](../formats/), whose Part 1 is the format's Zarr convention, and its registry entry,
`<name>/profile.json`, is beside it. A format's document is numbered on its own (its
Part 2 after its Part 1, its Part 3 after its Part 2), and other documents cite its sections by its name
(`formats/<name>/spec.md §n`), so adding a profile adds its own files and renumbers nothing
else. The profiles, rendered from the registry:

<!-- profiles:spec-list -->
The list is rendered from the registry, [formats/](../formats/), when the documentation site is built: see it on [the site](https://d-v-b.github.io/refkv/spec/zarrify.html#profiles).
<!-- /profiles -->

A profile's Part 2 starts by naming its section and the profiles it builds on.

**Conventions and versions.** Each format's Part 1 is a convention of the [Zarr conventions
framework](https://github.com/zarr-conventions/zarr-conventions-spec), declared by a convention
metadata object (CMO) whose type and value its section 1 gives, under the key `refkv_zarrified`,
which is also the convention's `name`: the framework asks a nesting convention's `name` to be its
key, and a key without a colon is not mistaken for a namespace prefix. Each convention has a
**version**, an integer its document's header states, and a UUID, the same for every version:

- **Until refkv 1.0**, every convention is at version **0**, in the 0.x releases too. Version 0
  promises nothing: any change may change an output; the document's changelog records its changes.
  Its CMO's URLs are the documentation site's names for the convention,
  `https://d-v-b.github.io/refkv/conventions/<p>/schema.json` and
  `https://d-v-b.github.io/refkv/conventions/<p>/`, which follow the development branch: they
  name the convention, not a file of the repository, so the site MUST serve them (the schema, and
  the document's page or a redirect to it) wherever the files live, and its build fails when it
  does not.
- **At refkv 1.0**, every convention becomes version 1, tagged `zarrify-<p>-v1` in the refkv
  repository. From then on a convention's version increases by 1 whenever the format's output
  ([§1.1](#11-output-and-equivalence): the hierarchy its convention specifies, with the references
  its profile specifies) changes for some input, including whether the input is accepted (a
  **breaking change**), and only then: an
  editorial change, a change to another format, or a change to refkv's implementation that leaves
  every output as it was, leaves it as it is. Version `N` of the convention for format `p` is
  tagged `zarrify-<p>-v<N>`, and its CMO's URLs name the files at that tag; a tag's files never
  change, so no CMO's URLs break.
- A reader that relies on a convention MUST reject a hierarchy whose version it does not know, as
  each convention's JSON Schema does.

The rules that every convention may follow (attributes, arrays, images, units, source metadata
as JSON, source values as arrays, the source's bytes, dataset layouts, coded streams) are stated
in each format's document, in its Part 3, for that format alone, so that each document reads alone
([docs/contributing/format-documents.md](../docs/contributing/format-documents.md) is the grammar of a document).

**Changelogs and profile revisions.** Each format's document records its own changes, one file
per change, in its **changelog**, `formats/<name>/changes/`, which the paragraph after its
version line points to. A change's file is named `<date>-<slug>.md`, and holds one paragraph:
`Changed <date>: ` and what changed, with links to the sections it changed, or
`Changed <date>, with no change to any output: ` for a change that no output shows (a
clarification, a table that states what refkv already wrote). After the pointer the document says
`Added <date>.`, or, for a document that predates its changelog, points to the log of the
revisions of VIRTUALIZE.md, this document's earlier name, which records its changes up to
2026-10-21. A change to a document's text outside its changelog (but for the blocks
generated from the registry) adds a file, which `tools/changelog.py` checks. A
**profile revision** is a profile's document as of a change's date: two zarrifiers conform to
the same profile revision ([§1.1](#11-output-and-equivalence)) when they follow the document
as of the same date. This document's own changes, and those of each other document directly in
`spec/` that keeps a changelog, are recorded in the same form, each document's in
`spec/changes/<name>/` (the reference value type's revisions are in
[REVISIONS.md](REVISIONS.md)). [§1](#1-introduction) and [§2](#2-the-zarr-layout)
apply to every profile, and to a store input's in particular the store input rules of
[§1.4](#14-store-inputs)–[§1.6](#16-json-documents). The output has the convention's layout
for the input ([§2](#2-the-zarr-layout)); the profile says how the input is read, which inputs
are rejected, and how each chunk references the input. In Part 2, "the convention §n" is a
section of Part 1.

## Appendix A. Conformance

This section is informative. There are two maintained implementations:
- the Python reference, `python -m refkv.zarrify <url> <out.vzip>`
  (`python/src/refkv/zarrify/`);
- the browser one, `js/src/zarrify/`, run under Node by
  `js/conformance/zarrify.ts`.

Every profile is the Rust core's (`rust/refkv-core`: its parser or store
format and its projection), which both implementations drive;
each host holds what it shares across profiles (`common`, and `store` for
store inputs: the listing, the object reader and the JSON reader of
[§1.4](#14-store-inputs)–[§1.6](#16-json-documents)).

**Resource limit.** The browser implementation fails (it does not reject)
a store whose listing has more than 100000 objects (counting every listed
`Contents`, ignored or not). Each chunk becomes a source and an entry, about
250 bytes of archive held in memory, and the listing takes one request per
1000 keys, so the limit bounds the archive at about 25 MB and the listing at
100 sequential requests. The same limit applies to a SAFE zip file's
entries. The Python reference has no limit of its own beyond 2^24 objects, past which every zarrifier
rejects the store (`budget: more than 16777216 objects (limit "objects")`);
its run on a 470000-chunk OpenOrganelle level is recorded in
[revision 12 of the revision log](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md#revision-12-store-inputs-n5-and-zarr-v2). Store profiles do not shard
([§2.1](#21-virtual-shards)): no store convention asks for shards.

Implementations were written from this document alone, round by round (they are in git
history); [the revision log](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md) records what each
round found and how this document changed, up to revision 29; since then each
profile's document records its own changes.

Both write the pins of [§1.2](#12-input) and [§1.4](#14-store-inputs), and record checksums when asked to
(`--checksums`, after the two arguments, in either command). Both read under the defaults of
[spec/refkv.md §6.7](refkv.md#67-reader-policy)'s reader policy, so they refuse loopback,
private, link-local and special hosts, and requests through a proxy, unless the application
allows private hosts or unchecked proxies (the same settings, and `--allow-private-hosts` on
their command lines).

`tools/compare.py` runs implementations on a corpus and
compares their outputs by [§1.1](#11-output-and-equivalence) (`conformance/zarrify/HARNESS.md`
describes the command an implementation provides). The corpus has:
- the synthetic files and stores in `formats/<profile>/fixtures/`, including inputs
  each profile rejects (the files of the suffixes the registry,
  [formats/](../formats/), gives the profile;
  a store profile's one directory per store);
- the 205 OME-TIFFs of IDR idr0096;
- public files and stores of every profile, listed in
  `formats/<profile>/conformance/corpus.txt` (NDPI's in TIFF's), each
  file saying where its inputs come from.

The harness's proxy (`tools/proxy.py`) serves the synthetic
stores, and forwards remote ones, with the listing operation of [§1.5](#15-listing-a-store). It
is a Hub endpoint too, under `hub/` (`HF_ENDPOINT`, for the zarrifiers it
runs): the synthetic stores as directories of the model repository
`f/fixtures`, and remote Hub repositories forwarded from `https://huggingface.co`.

Pixel correctness is checked separately, against an independent reader of
the format, by the format's tests (`formats/<profile>/tests/`), on the Python
implementation's outputs, which the comparison above holds the browser's to; the test's
docstring names the reader and what it compares (the format's README,
`formats/<profile>/docs/README.md`, says so too).

The conventions of [conventions §2](conventions.md#2-attributes) are checked by `python/tests/test_zarrify_conventions.py`:
it runs every synthetic file and store through both implementations,
validates every node that declares a convention against that convention's
JSON Schema (`formats/<p>/schema.json`, written by
`tools/generate_schemas.py`), and checks that every node with source
metadata declares it. After each merge to `main`, the workflow `tag-conventions`
(`.github/workflows/tag-conventions.yml`; `just tag-conventions` does the same by hand, without
pushing) creates the `zarrify-<p>-v<N>` tags that the convention URLs name, from version 1 on, each
at the merge that set its version, reading the versions from the registry; at version 0 the URLs name the documentation site
([conventions §1](conventions.md#1-conventions)). Every pull request checks that a tagged
convention whose outputs changed since its tag (the manifests' digests,
each fixture directory's manifest under `formats/<p>/conformance/`, at the tag and now) has a raised version
(`tools/versions.py check`, part of `just sections`). A rejection counts as one output,
whatever its message.

Only the TIFF and ND2 profiles have been through the independent
implementation rounds (revisions 1 to 4); every profile added since
([the revision log](https://github.com/d-v-b/refkv/blob/history/zarrify-revisions/spec/history/virtualize/REVISIONS.md) says when) has not.
