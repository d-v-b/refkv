# Mapping image formats to Zarr: techniques

refkv maps about two dozen source formats ([the formats table](../docs/zarrify/README.md#formats):
image files, chunked array stores, and Sentinel-2 SAFE products, a directory or a zip file
of JPEG 2000 bands and XML metadata, audio and video files, and HDF4, HDF5, netCDF3, GRIB and NumPy files) to
Zarr v3 without copying their data.

Doing the same thing two dozen times shows which problems recur, and which
techniques solve them for any format. This document collects those
techniques. It then proposes, from them, how the conventions should
treat a source's metadata. It is a design note: the conventions
([spec/conventions.md](../spec/conventions.md) and each format's document) are normative, and
this document is not.

## 1. Three kinds of information

Every source mixes three kinds of information, and the mapping treats
each kind differently.

1. **Data**: the pixels, and other arrays of values.
   - Data becomes Zarr chunks that reference the source's bytes in place.
2. **Layout**: where the bytes are and how to decode them.
   - Examples:
     - offsets and byte counts (TIFF `TileOffsets`, the ND2 chunk map,
       DICOM offset tables, HDF5 B-trees);
     - compression tables (`JPEGTables`, restart intervals);
     - padding, block headers, and the container's own versioning.
   - Layout is *consumed*: it determines the Zarr array metadata (shape,
     chunk grid, codecs) and the chunk references. It is not recorded
     anywhere else, because it means nothing on its own, and its JSON form
     is what makes metadata large (an ND2 file's 25–86 MB root documents
     were almost entirely per-frame binary blobs).
3. **Semantic metadata**: what the data means.
   - Examples: units, acquisition settings, channel names, instrument,
     patient or study, timestamps, positions.
   - It has a natural JSON form: text, numbers, and trees of them. It goes
     into attributes, translated by fixed rules so that independent
     producers agree.
   - When semantic metadata is a *stream of numbers* (one value per frame,
     a lookup table), it is data again, and becomes an array ([§4](#4-numeric-metadata-as-arrays)).

The test for which kind a value is: would a scientist reading the
hierarchy want it, and can it be written as JSON without encoding bytes?
An ICC profile is meaningful but opaque. Its bytes stay in the source.

## 2. Chunks from the source's own units

A chunk is one unit that the source already encodes independently: a
tile, a strip, a frame, a block, or a chunk object. The Zarr chunk grid is
the source's grid. Most of the work is making each unit decode on its
own with a standard codec. The same few techniques recur:

| problem | technique | where |
|---|---|---|
| the unit omits shared headers (JPEG tables, color transform) | prepend a shared byte string, held once in the archive (a data source), to every reference | TIFF/SVS JPEG tiles, DICOM JPEG frames, NDPI, SAFE (a JPEG 2000 main header) |
| the unit is one tile of a codestream (a JPEG 2000 tile-part) | a standalone codestream per tile: a literal SIZ that places the tile where the file does on the reference grid, the shared main header, a literal SOT, and the tile-part's body | SAFE |
| the unit is smaller than the chunk at the edge | pad the codestream with empty tiles on the same reference grid (each a tile-part of empty packets, one per layer, component, resolution and precinct), so that it decodes to the chunk shape with any decoder | SAFE |
| the whole array is one compressed stream with no index of its blocks (a gzip-encoded NRRD) | one chunk of the whole array, referencing the stream, decoded by the `gzip` or `numcodecs.bz2` codec: coarse, but nothing is copied | NRRD (`gzip`, `bzip2`), ENVI (`file compression = 1`) |
| the unit is too large to be a chunk (one JPEG strip per level) | cut it at the format's own resynchronization points (restart markers), and rewrite each piece's header as literal bytes | NDPI |
| rows have padding | one byte range per row, gathered into one chunk | ND2 |
| the unit is too small to be a chunk (a strip of one row, so a key a row), and is uncompressed | several units as one chunk: one range where they are contiguous, a range each where they are not, up to a limit in bytes and in units | TIFF uncompressed strips |
| the unit is too small to be a chunk, and is its own compressed stream, or a read of part of a larger chunk should stay cheap | **a virtual shard**: the units are inner chunks of the stock `sharding_indexed` codec, and one reference holds their ranges and a literal index, with no new codec and nothing decoded | TIFF LZW, Deflate and zstd strips; FLAC frames |
| units carry a per-unit header | a codec that parses it, rather than layout tricks | N5 (`n5_default`) |
| units are too many to reference (a billion chunks), but groups of them are regular boxes of the grid with an index of their own | one reference per group, whole, and a codec that reads the group's own index when a unit is read: the output comes from the listing alone | Neuroglancer precomputed (`refkv.precomputed`) |
| a unit's decoded shape depends on where it lies, which a codec is not told (a chunk clipped by the volume's end) | a small literal before each reference that gives its position, read for no request | Neuroglancer precomputed |
| units carry a few header bytes before a standard stream | a range that starts after them; the header's one meaningful bit becomes a codec | CZI (the Zstd1 header, whose hi-lo flag is `numcodecs.shuffle`) |
| the unit's bytes are a transform of the pixels a standard codec undoes (16-bit values split into low and high bytes) | that codec in the chain, before the compressor | CZI (`bytes`, `numcodecs.shuffle`, `zstd`) |
| the unit's values are differences along a row (a horizontal predictor) | an array-to-array codec before `bytes` that sums them back along that axis | TIFF Predictor 2 (`imagecodecs_delta`, `bytes`, `refkv.tiff_lzw`) |
| the unit's bytes are reordered by significance and differenced (a floating-point predictor), so that they are not yet values in any byte order | an array-to-bytes codec in the place of `bytes` | TIFF Predictor 3 (`imagecodecs_floatpred`, `numcodecs.zlib`) |
| the last column or row of units is narrower (a region clipped by the scan) | the zarr-extensions `rectilinear` chunk grid, a run of full chunks and one short one per axis | CZI pyramid levels |
| the last strip of an image is short, and its stream cannot be extended | the `rectilinear` chunk grid, a chunk a strip, unsharded | TIFF Deflate, zstd, JPEG and JPEG 2000 strips |
| the last strip of an image is short | pad it to the chunk: a zero data source after an uncompressed strip, or a literal tail (a Clear code, a run of zeros, an end code) spliced into an LZW stream where its output reaches the strip's size, so the grid stays regular | QPTIFF levels in strips |
| a unit's stream runs past the unit (an encoder's malformed end code) | a codec that decodes into the chunk's size and stops there, as the format's own readers do | QPTIFF LZW tiles (`refkv.tiff_lzw`) |
| units lie at arbitrary positions, overlapping (stage tile scans) | one array per position, holding all its planes, and recording where it lies; repeated planes at one position in further arrays | CZI tiles |
| samples are interleaved, or the order is Fortran | a `transpose` codec | TIFF, ND2, NIfTI RGB, Zarr v2 `order: F` |
| byte order | the `bytes` codec's `endian` | everywhere |
| elements narrower than a byte (1- and 4-bit values, 4- and 6-bit floats), packed least significant bit first | the zarr-extensions `packbits` codec (bit packing, not TIFF's PackBits) in place of `bytes`, and chunks cut where a run of elements starts on a byte (else one chunk) | safetensors `F4`, `F6_*`; DICOM Bits Allocated 1; MRC mode 101 |
| edge units are truncated or padded | a codec that tolerates it (N5), or stores matching Zarr's whole-edge rule (HDF5); chunks wholly outside the image are dropped | N5, IMS |
| units are missing | no entry: the chunk reads as the fill value | ND2 missing frames, HDF5 unallocated chunks, sparse Zarr |
| the source's key scheme | a chunk key encoding that reproduces it | Zarr v2 and N5 via the `v2` encoding |

**Reach for a virtual shard first when units are small and many**
([zarrify §2.1](../spec/zarrify.md#21-virtual-shards)). It is the only technique here that gathers units
without changing how each one decodes, so it needs no new codec and works for compressed units,
which joining cannot do. A key per unit costs about 100 bytes of an archive; a unit in a shard costs
16, plus its range when it does not meet the one before. A partial read stays exact. What it does not
do is make every reader cheaper: a reader that fetches one inner chunk at a time asks its store for
as many values as before, and only a store that merges reads spares the source. The limit is the 65,519-byte payload of a reference, which rules it out at the scale of a
Neuroglancer precomputed shard ([precomputed](../formats/precomputed/spec.md)), and it needs a regular grid
of units that share a shape.

A format whose units can't be made to decode independently (multi-file
series, TILED_SPARSE) is rejected rather than approximated. (LZW tiles and
strips do decode independently, each its own stream: TIFF and QPTIFF read
them with refkv's `refkv.tiff_lzw` codec; so do a TIFF's horizontally
differenced ones, whose differences restart at each row: `imagecodecs_delta`
sums them back.)

## 3. Axes, grids and coordinates

- **Find the logical grid, then map frames onto it.** Sources number their
  planes in their own order, and the mapping recovers the grid:
  - ND2 flattens a tree of loops;
  - OME-TIFF uses `TiffData` with `DimensionOrder`;
  - DICOM uses the Frame Increment Pointer;
  - Imaris uses `ResolutionLevel` / `TimePoint` / `Channel` groups.

  Positions that don't share a grid become separate images (the
  bioformats2raw layout).
- **Find the lattice, not just the grid.** Some sources hold tiles by
  position rather than by index (CZI). Tiles that sit on one lattice
  (equal tiles, without overlap, the last column and row possibly
  clipped) are one image level; tiles that overlap or sit off the lattice
  cannot be stitched without choosing a blend, so each position stays an
  array of its own, in the same pixel frame, and the choice is left to the
  reader.
- **Axis type matters as much as size.** Cine frames are `t`, not `z`. A
  NIfTI `dim` beyond 5 has no axis. An unknown loop type rejects the input.
- **Coordinates need care at three points.**
  - Scale and translation must be representable: an affine that rotates or
    flips is not, so it is recorded but not applied.
  - Positions given for the center of an image or a voxel need an offset:
    a stage center becomes a corner; a downsampled voxel is centered
    `(f − 1) / 2` source voxels in.
  - Index order may run against physical order, as with a negative z step.
- **Defaults are not data.** A unit a format assumes but the file never
  wrote (TIFF's ResolutionUnit, a 72-dpi resolution) is not a calibration.

## 4. Numeric metadata as arrays

Some semantic metadata is a column of numbers: frame times, stage
positions per frame, exposure per plane, lookup tables, per-frame focus
offsets. As JSON these are large and awkward. As Zarr arrays they are
compact, typed and sliceable, and they can be **aligned with the image**:
an array whose dimensions are the image's non-spatial axes, `(t, c, z)`,
holds one value per plane, so a reader slices it with the same indices
as the pixels.

Three sources of such arrays, by how the values are stored:

1. **A contiguous binary stream** in a layout the format defines (ND2
   `CustomData|AcqTimesCache!` and the X/Y/Z stage arrays as float64,
   long numeric TIFF tags, DICOM `OF`/`OD`/`OL`/`OV` elements): a virtual
   array whose chunk references the stream in place.
2. **Values scattered one per frame** (the timestamp at the head of each
   ND2 frame, one value per IFD): a reference can gather them, but reading
   it then costs one request per frame. Copying them into an inline,
   rechunked entry costs a few bytes per frame and one request. Use inline
   bytes, in a fixed encoding, so the output stays repeatable.
3. **Values derived from structured metadata** (z positions from OME-XML
   `Plane` elements, DICOM per-frame Image Position (Patient)): nothing to
   reference, so these are inline arrays computed by rules the convention
   states.

A frame-indexed stream is reshaped to the frame grid of [§3](#3-axes-grids-and-coordinates). ND2's frame
`f` is row-major over its loops, so its `AcqTimesCache` becomes a
`(t, p, z)` array, aligned with the images.

## 5. Metadata that scales with the data

Metadata that grows with the number of frames, planes or channels
doesn't belong in the root's `zarr.json`, which every reader fetches
before any pixel. Examples:
- DICOM's Per-frame Functional Groups (one item per frame);
- an OME-TIFF's one IFD per plane;
- Imaris's per-channel groups;
- ND2's event list and per-frame metadata.

Those collections go on a separate node: a child group of the image,
which only a reader who wants them opens, holding the [§4](#4-numeric-metadata-as-arrays) arrays as well.
The root keeps the file-level description, which is small.

A source that is itself a tree (HDF5) is best mirrored: one Zarr group per
group, one array per dataset, attributes as JSON on the node they belong to.
No document then grows with the file, a reader opens only the part it
wants, and the mapping is easy to state and to invert. The one exception
is data the image already holds (Imaris's `Data` datasets): the layout
names it instead of referencing its chunks twice.

## 6. Repeatable translation

The machinery that made eleven formats agree across two implementations:

- **One rule per value type.** Integers are exact JSON integers at any
  magnitude (a reader parses those beyond 2^53 as big integers). NaN
  and the infinities become strings. Text is UTF-8 if valid, else a tagged
  ISO 8859-1 reading.
- **One reading per format.** A generic walker over the format's own
  structure handles every case alike: TIFF tags, ND2 lite-variant trees,
  DICOM datasets, HDF5 attributes, NIfTI fields. It replaces a curated
  list of fields.
- **Budgets** bound the output. They must be counted in emitted bytes,
  and kept small once layout and streams are gone.
- **Source metadata never rejects.** What the layout needs is checked and
  rejects the input. What only the metadata reads falls back to absent
  or `null`, by a stated rule.
- **Verification on three axes:**
  - two implementations compared on every fixture, public corpus file and
    seeded mutant;
  - each compared with an independent reader of the format (tifffile,
    `nd2`, pydicom, nibabel, h5py);
  - schemas for every declaring node.

## 7. Proposal: the conventions' source metadata

This table is a historical proposal: it misses formats, and is not extended to new ones.
What a format's convention keeps is in its document's section on source metadata.

From [§1](#1-three-kinds-of-information), [§4](#4-numeric-metadata-as-arrays) and [§5](#5-metadata-that-scales-with-the-data):

| format | root `S` (small, file-level) | metadata node `S` | arrays |
|---|---|---|---|
| TIFF, NDPI | byte order, BigTIFF | each IFD's semantic tags: text tags (ImageDescription, Software, DateTime, Make, private text), numeric tags up to N values; not layout tags (offsets, counts, SubIFDs, EXIF/GPS pointers, JPEGTables) and not opaque BYTE/UNDEFINED values (ICC), except XMP (700) as text | numeric tags of more than N values (ColorMap, TransferFunction, private tables) |
| ND2 | the file-level lite-variant chunks: attributes, experiment, text info, calibration, picture metadata of frame 0 | events, the per-frame `ImageMetadataSeqLV\|n!` | the known `CustomData` streams (frame times, X/Y/Z, PFS, exposure), reshaped to the frame grid; frame timestamps inline when `AcqTimesCache` is absent; other binary chunks omitted |
| DICOM | the dataset without Per-frame Functional Groups and without binary-VR values | Per-frame Functional Groups | `OF`/`OD`/`OL`/`OV` values; optionally derived per-frame position and time arrays |
| NIfTI | the header; text extensions (comment, AFNI and CIFTI XML, JSON) as text; a derived orientation (which affine, whether it is applied) | none | none |
| NRRD | every field (its descriptor as text), every key/value pair and comment; the data type, encoding, byte order, each axis's image axis, whether the orientation is applied | none | none |
| ENVI | every field of the header (its value as text) and every comment; the data type, interleave, byte order, compression and the data file's key | none | none |
| MRC | the header; the kind of file, the data type, whether the axis map is applied, the voxel size; the extended header by reference | none | none |
| LIF | the version | none | none; each image's element, memory block, dimensions and channels (and a tile's stage position) on its image group; the XML header and every block by reference |
| MP4 | the brands, the movie's timescale and duration, and every track (its handler, codec, and why it is not zarrified when it is not); each track's timescale, edit list, size or sample rate, and the SPS's profile and level, on its group | none | each track's samples, by reference; the boxes and their tables stay in the file's bytes |
| MP3 | the stream's parameters (version, sample rate, channels, frames, bitrate), the Xing or Info frame's counts and LAME fields, the ID3v1 tag's fields; the ID3v2 and APE tags, and every frame, by reference | none | none |
| FLAC | the stream's parameters, STREAMINFO's fields (its MD5 as hex), each metadata block's type and size, the Vorbis comments, the cue sheet, each picture's fields, the seek table's counts, the ID3v2 and ID3v1 tags' fields | none | each picture's data, by reference (`pictures/<i>`) |
| HDF4 | the library version that wrote the file; the file's attributes beside the convention's, HDF-EOS2's ODL text whole | each group's Vgroup ref and class, each dataset's refs, number type, storage and chunk shape, and each table's class and fields, with the members not presented and their reasons; attributes beside the convention's | none; the descriptor blocks and header elements in the file's bytes, which the hierarchy references |
| netCDF3 | the format and version, the record count as written and as used, the record size, the header's length and every dimension; the global attributes beside the convention's | each variable's position, type, `begin`, `vsize` and whether it is a record variable, with the variables not presented and their reasons; attributes beside the convention's | none; the header in the file's bytes, which the hierarchy references |
| H5J | the root's and `/Channels`'s attributes; every channel, with where it is or why it is not zarrified | each channel's dataset attributes, its MP4 file's place, brands and timescale, and its track's codec, size, bit depth, profile, level and sync samples, on its image group | none; the HDF5 file and each channel's MP4 boxes in the file's bytes, which the hierarchy references |
| IMS | none | none: the HDF5 tree (each group's attributes, links and named datatypes) stays in the file's bytes, which the hierarchy references | none: the datasets but the image's (histograms, thumbnail, `DataSetTimes`, `Scene8` tables) stay in the file's bytes |
| N5 | each node's `attributes.json` without its layout members (`dimensions`, `blockSize`, `dataType`, `compression`, `n5`) | none | none |
| Neuroglancer precomputed | the `info` document, every member, and on each array its scale; scales not presented, each with its reason | none | none |
| Zarr v2, OME-Zarr | each node's `.zattrs` | none | none |
| Zarr v3 | none: attributes stay in place, but `refkv_zarrified` and a `zarr_conventions` that would collide | none | none |
| CZI | the file header (version, GUIDs) | the attachment directory's entries (name, type, GUID, the form of their data), within a 64 KiB budget | the directory as copied typed columns, one per field and dimension; subblock metadata, attachments and unplaced data as families; the metadata XML, attachments (time stamps and focus positions typed, event lists as columns), unreferenced segments and the tail by reference |
| safetensors | the header's length and `__metadata__`, and every tensor's entry as written (name, `dtype`, shape, `data_offsets`, other members), with its path or the reason it is not presented | none | none; the header and each tensor's data by reference |
| SAFE | the product's identity (a fixed set of fields, a derived convenience); per band, the values that interpret it (band id, wavelengths, gains, irradiance, quantification and offsets), recorded and not applied; GeoZarr `proj` and `spatial` on the resolution groups | the XML documents as text within a 64 KiB budget, and the keys of the rest | the XML documents past the budget, and each band file's JP2 header, as arrays of bytes; every other file kept whole |

## 8. Questions the conventions settled

This note's proposal came before the conventions, and they settled the questions it left open:

1. **The metadata node's name and place:** the group `refkv_source`, a child of the root,
   which declares the convention ([conventions §2](../spec/conventions.md#2-attributes)); OME-NGFF
   readers ignore it.
2. **Array naming:** names from the source, as the source's own specification names its
   structures, which needs no dictionary per format.
3. **Where an inline array is too large:** a profile's references have a budget
   ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)); an input past it is rejected.
4. **N**, the count above which a numeric tag becomes an array: there is none. A value the
   convention does not present stays in the source's bytes, which the hierarchy references
   ([conventions §8](../spec/conventions.md#8-the-sources-bytes)), so no threshold picks the values
   that become arrays.
5. **Index order vs physical order:** option 1. ND2's z index is flipped for a negative
   `dZStep`, so that z increases with position
   ([nd2.md §4.3](../formats/nd2/spec.md#43-output)).
