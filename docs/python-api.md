# The Python API

Every public name of the Python package `refkv`, by module: one line on what it is, and a link to
where it is documented in depth. A name that is not here is private, whatever its spelling, and
may change in any release. So is a module this page has no section for: its `__all__`, if it has
one, lists what refkv's own modules import from it. Each module here has an `__all__` that lists
exactly the names its section lists: [python/tests/test_public_api.py](../python/tests/test_public_api.py)
reads this page, checks both ways, and imports every name. The names of
`refkv.experimental_virtualizarr` are public but experimental: they can change in any release,
with no deprecation period.

A bullet that names a module followed by `.*` stands for every name of that module's `__all__`, and
`<m>` in a module's name stands for the package of each format under `refkv.formats` that has
that module: what is one name per format or per profile is found by discovery, not listed here.

## `refkv`

Reference stores, in memory and saved ([spec/refkv.md](../spec/refkv.md);
[python/README.md](../python/README.md)).

- `ReferenceStore`: a store in memory, each key bytes or a reference; `save_vzip` and `save_phkv` write it ([virtual-datasets.md](virtual-datasets.md#an-example-five-years-of-sea-surface-temperature)).
- `Summary`: what `ReferenceStore.save_vzip` wrote ([refstore.py](../python/src/refkv/refstore.py)).
- `open`: a saved store, opened as a store that reads the same values, with either binding ([spec/refkv.md §6.1](../spec/refkv.md#61-opening)).
- `vzip_to_phkv`: converts a vzip archive to a phkv store ([spec/bindings/phkv.md](../spec/bindings/phkv.md)).
- `phkv_to_vzip`: converts a phkv store to a vzip archive ([spec/bindings/phkv.md](../spec/bindings/phkv.md)).
- `Range`: bytes of a source, or literal bytes: one part of a reference ([spec/refkv.md §4.2](../spec/refkv.md#42-range)).
- `Concat`: a reference made of several ranges ([spec/refkv.md §4.3](../spec/refkv.md#43-concat)).
- `Source`: one entry of a store's source table ([spec/refkv.md §5](../spec/refkv.md#5-source-table)).
- `RangeRequest`: a request for bytes `[start, end)` of a value ([spec/refkv.md §6.2](../spec/refkv.md#62-operations)).
- `OffsetRequest`: a request for a value's bytes from an offset on ([spec/refkv.md §6.2](../spec/refkv.md#62-operations)).
- `SuffixRequest`: a request for the last bytes of a value ([spec/refkv.md §6.2](../spec/refkv.md#62-operations)).
- `Policy`: what a store may read, and its resource limits ([spec/refkv.md §6.7](../spec/refkv.md#67-reader-policy)).
- `Stats`: the requests a store made, and the bytes they returned ([reader.py](../python/src/refkv/reader.py)).
- `public_s3_url`: the public HTTPS URL of an `s3://` object ([virtual-datasets.md](virtual-datasets.md#publishing)).

## `refkv.zarrify`

Image files and array stores presented as Zarr, without copying their data
([zarrify/README.md](zarrify/README.md); [spec/zarrify.md](../spec/zarrify.md)).

- `zarrify`: the file or store at a location, zarrified into a `refkv.ReferenceStore` ([zarrify/README.md](zarrify/README.md#two-ways-to-run-it)).
- `zarrify_async`: `zarrify`, as a coroutine ([zarrify/README.md](zarrify/README.md#two-ways-to-run-it)).
- `zarrify_store`: `zarrify` of a store whose location does not say it is one ([spec/zarrify.md §1.4](../spec/zarrify.md#14-store-inputs)).
- `zarrify_store_async`: `zarrify_store`, as a coroutine ([spec/zarrify.md §1.4](../spec/zarrify.md#14-store-inputs)).
- `Source`: a file to zarrify by a named profile, its first bytes untested ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).
- `Store`: a store to zarrify by a named profile, its root's keys untested ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).
- `refkv.pipeline.profile_classes.*`: one `Source` or `Store` class per profile, generated from the profile registry ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).
- `Image`: the format's image layout, the root of every output ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).
- `Dataset`: the format's dataset layout, written beside the image ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).
- `Layout`: a plugin layout to write instead of refkv's own ([layout-plugins.md](layout-plugins.md)).
- `Chunking`: how refkv's convention cuts a source into chunks ([zarrify/README.md](zarrify/README.md#large-chunks)).
- `Rejected`: the input is not one the profile accepts ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).
- `Failed`: refkv failed on an input it accepted, by no fault of the input ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).
- `ListingFailed`: a store's listing could not be read ([spec/zarrify.md §1.4](../spec/zarrify.md#14-store-inputs)).
- `StoreLimit`: a store over one of refkv's resource limits ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).

## `refkv.build`

Tools to build an output from refkv's IR, as refkv's own projections do ([build.md](build.md)).

- `read`: an input read as `zarrify` reads it, into a `Parsed` ([build.md](build.md#reading-an-input)).
- `read_async`: `read`, as a coroutine ([build.md](build.md#reading-an-input)).
- `read_source`: the source an archive refkv wrote was made from, read again as `read` reads it ([build.md](build.md#reading-an-input)).
- `read_source_async`: `read_source`, as a coroutine ([build.md](build.md#reading-an-input)).
- `Parsed`: an input as `read` read it: its profile, its IR and its sources ([build.md](build.md#reading-an-input)).
- `NoIrError`: an input whose run keeps no IR, which `read` cannot give ([build.md](build.md#reading-an-input)).
- `Chunking`: how refkv's convention cuts a source into chunks, which `read` takes ([build.md](build.md#reading-an-input)).
- `MAX_BYTES`: the default bound on what `Parsed.bytes` reads from the sources ([build.md](build.md#reading-an-input)).
- `Value`: a reference value, its parts in order ([build.md](build.md#values)).
- `Part`: one part of a value: a `Ref`, `Literal`, `Shared`, `Data` or `Zeros` ([build.md](build.md#values)).
- `Ref`: bytes of a url source of an input ([build.md](build.md#values)).
- `Literal`: bytes held in the reference itself ([build.md](build.md#values)).
- `Shared`: bytes a convention shares between references, sealed as a data source ([build.md](build.md#values)).
- `Data`: bytes of a data source of the caller's own ([build.md](build.md#values)).
- `Zeros`: zero bytes, of the zero data source ([build.md](build.md#values)).
- `Copy`: bytes of a `Ref` copied into the output, as an edge chunk too large to pad is ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `value`: a value, a part or a sequence of parts as a `Value` ([build.md](build.md#values)).
- `concat`: the one value of several values' parts, in order ([build.md](build.md#values)).
- `cut`: the value that reads a slice of what another reads ([build.md](build.md#values)).
- `fits`: why `seal` might not write a value, measured before the sources are numbered ([build.md](build.md#sealing)).
- `payload_size`: the most a value's payload may be once sealed ([build.md](build.md#sealing)).
- `Array`: a Zarr v3 array of values ([build.md](build.md#arrays-as-the-source-stores-them)).
- `Written`: an output's entries, each bytes or a value, with their placement ([build.md](build.md#sealing)).
- `seal`: an output as a `refkv.ReferenceStore`, checked against the sources refkv opened ([build.md](build.md#sealing)).
- `SealError`: why `seal` refuses an output ([build.md](build.md#sealing)).
- `CODES`: the codes of a `SealError` ([spec/layout.md §4](../spec/layout.md#4-sealing-the-output)).
- `MAX_PAYLOAD`: the most bytes a reference's payload holds ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).
- `MAX_SOURCES`: the most sources an output's source table holds ([spec/refkv.md §6.7](../spec/refkv.md#67-reader-policy)).
- `project`: refkv's own output of a `Parsed`, as values ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `project_async`: `project`, as a coroutine ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `Projected`: the output `project` gives ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `stored_array`: a stored array of the IR, as a Zarr v3 array of values ([build.md](build.md#arrays-as-the-source-stores-them)).
- `zarr_codecs`: the Zarr v3 codecs that undo an IR codec chain ([build.md](build.md#arrays-as-the-source-stores-them)).
- `declaration`: the attributes of a node of an output that follows refkv's convention ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `source`: the references to an input's bytes, under the source metadata node ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `filled`: a value with its `Copy` parts as the bytes they stand for ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `grid`: a C-order array of contiguous elements, cut into chunks of values ([build.md](build.md#a-tiff-made-of-several)).
- `gzip_member`: a raw deflate stream as a gzip member, which the `gzip` codec reads ([build.md](build.md#the-pieces-of-refkvs-own-output)).
- `apply`: what `zarrify` does with a plugin layout: the plugin's output, sealed ([layout-plugins.md](layout-plugins.md#what-refkv-checks)).
- `refkv.routines.*`: every routine of `refkv.routines`, by the name its module exports ([spec/layout.md §5](../spec/layout.md#5-helpers)).

## `refkv.ir`

refkv's intermediate representation, as the Rust core gives it ([build.md](build.md#reading-an-input);
[design/IR.md](../design/IR.md)).

- `Ir`: a source's IR: its elements, their values and their bytes ([build.md](build.md#reading-an-input)).
- `Kind`: an IR element's kind ([design/IR.md §1](../design/IR.md#1-elements)).
- `Value`: a decoded IR value ([design/IR.md §1](../design/IR.md#1-elements)).
- `Unit`: a unit of a stored array, a row of the chunk map ([spec/stored-array.md](../spec/stored-array.md)).
- `sniff`: the format a file's first bytes give, if any ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).

## `refkv.layouts`

Layouts written by plugins: the plugin API ([layout-plugins.md](layout-plugins.md);
[spec/layout.md](../spec/layout.md)). A plugin is registered under the entry-point group
`refkv.layouts` ([below](#entry-points)).

- `Layout`: a plugin layout to write, by its entry point's name or as the plugin object ([layout-plugins.md](layout-plugins.md#a-plugin)).
- `Plugin`: what a plugin provides: `name`, `formats`, `options` and `write` ([spec/layout.md §1](../spec/layout.md#1-plugins)).
- `plan`: a call's plugin layout, loaded and checked before the input is opened ([spec/layout.md §1](../spec/layout.md#1-plugins)).
- `BASE_PROFILES`: the profiles a plugin may read ([spec/layout.md §2](../spec/layout.md#2-the-inputs)).
- `Entries`: an output's entries, keys from its root, as a plugin builds them ([spec/layout.md §3](../spec/layout.md#3-the-output)).
- `EntryValue`: the value of one of an output's entries ([spec/layout.md §3](../spec/layout.md#3-the-output)).
- `encode_entries`: an output's entries as bytes, one way only, to compare outputs ([spec/layout.md §7](../spec/layout.md#7-determinism)).
- `LayoutUsageError`: a plugin layout asked for wrongly ([layout-plugins.md](layout-plugins.md#when-a-layout-is-refused)).
- `LayoutRejected`: a plugin layout refused for this input ([layout-plugins.md](layout-plugins.md#when-a-layout-is-refused)).
- `LayoutFailed`: the plugin failed, or its output broke a rule ([layout-plugins.md](layout-plugins.md#when-a-layout-is-refused)).
- `Problem`: a problem `refkv.layouts.hierarchy.check` finds ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `SOURCE`: the source metadata node's name ([spec/zarrify.md §1.1](../spec/zarrify.md#11-output-and-equivalence)).
- `MAX_PAYLOAD`: the most bytes a reference's payload holds ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).
- `chunk_key`: the key of a chunk of an array, from its document ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `chunk_coords`: a chunk key's coordinates, from its array's document ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `dump`: a document as zarrify writes one: compact, strict JSON ([spec/layout.md §5](../spec/layout.md#5-helpers)).

## `refkv.layouts.hierarchy`

Zarr documents built and checked by hand, with the `layouts` extra ([spec/layout.md §5](../spec/layout.md#5-helpers)).

- `group`: a Zarr v3 group's `zarr.json` ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `array`: a Zarr v3 array's `zarr.json` ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `copy`: the entries of an array of refkv's own output, under another path ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `node_name`: checks a node's name, one key segment ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `check`: the problems of an output, as `seal` finds them and more ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `Problem`: a problem `check` finds ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `chunk_key`: the key of a chunk of an array, from its document ([spec/layout.md §5](../spec/layout.md#5-helpers)).
- `chunk_coords`: a chunk key's coordinates, from its array's document ([spec/layout.md §5](../spec/layout.md#5-helpers)).

## `refkv.layouts.apply`

- `apply`: the store of what a planned plugin layout writes, sealed, as `refkv.build.apply` gives it ([layout-plugins.md](layout-plugins.md#what-refkv-checks)).

## `refkv.layouts.convention`

refkv's own convention, as the built-in layout `refkv.convention` ([convention.py](../python/src/refkv/layouts/convention.py)).

- `Convention`: the layout `zarrify` writes unless a call names another ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).
- `LAYOUTS`: the names of the layouts its hierarchy may hold, the image's first ([spec/zarrify.md §1.7](../spec/zarrify.md#17-named-inputs-and-layouts)).

## `refkv.routines`

Routines of a format's convention that a layout may share with refkv's own projection
([spec/layout.md §5](../spec/layout.md#5-helpers); [routines](../python/src/refkv/routines/)).

- `NoCodec`: no Zarr codec undoes a coding ([coding.py](../python/src/refkv/routines/coding.py)).
- `gzip_codecs`: the codecs of a chunk that is a gzip stream ([coding.py](../python/src/refkv/routines/coding.py)).
- `hdf5_value`: a float value, written as the HDF5 profile writes an attribute's ([coding.py](../python/src/refkv/routines/coding.py)).
- `OmeImage`: the OME-Zarr image refkv's convention writes at an image's root ([ome.py](../python/src/refkv/routines/ome.py)).
- `ome_image`: an input's `OmeImage` ([ome.py](../python/src/refkv/routines/ome.py)).
- `ZarrHierarchy`: the Zarr convention's hierarchy of a Zarr store ([zarr.py](../python/src/refkv/routines/zarr.py)).
- `zarr_hierarchy`: an input's `ZarrHierarchy` ([zarr.py](../python/src/refkv/routines/zarr.py)).
- `refkv.formats.<m>.routines.*`: each format's own routines; its module's docstring says what they make ([formats](../python/src/refkv/formats/)).

## `refkv.zarr`

Reference stores read through zarr-python, with the `zarr` extra ([virtual-datasets.md](virtual-datasets.md)).

- `open`: a saved store, opened for zarr and xarray ([virtual-datasets.md](virtual-datasets.md#an-example-five-years-of-sea-surface-temperature)).
- `store`: a reference store as a read-only zarr store ([virtual-datasets.md](virtual-datasets.md#an-example-five-years-of-sea-surface-temperature)).
- `ZarrStore`: the read-only `zarr.abc.store.Store` both give ([zarr/\_\_init\_\_.py](../python/src/refkv/zarr/__init__.py)).

## `refkv.experimental_virtualizarr`

refkv as a VirtualiZarr parser, with the `virtualizarr` extra ([virtual-datasets.md](virtual-datasets.md#zarrifying-with-refkv-for-virtualizarr)). Experimental: its names, signatures and output can change in any release, with no deprecation period.

- `RefkvParser`: a VirtualiZarr parser that zarrifies a file ([virtual-datasets.md](virtual-datasets.md#zarrifying-with-refkv-for-virtualizarr)).
- `refkv.formats.<m>.virtualizarr_parser.*`: drop-in parsers, each for a VirtualiZarr parser refkv replaces: a class of its name and options, defined by its format's package and found here by discovery ([virtual-datasets.md](virtual-datasets.md#zarrifying-with-refkv-for-virtualizarr)).
- `manifest_store`: a reference store's hierarchy as a VirtualiZarr `ManifestStore` ([virtual-datasets.md](virtual-datasets.md#zarrifying-with-refkv-for-virtualizarr)).
- `DEFAULT_LAYOUT`: the layout `RefkvParser` writes by default, `refkv.experimental-virtualizarr` ([layout-plugins.md](layout-plugins.md#an-experimental-layout)).

## `refkv.convert`

A VirtualiZarr virtual dataset written as a vzip archive ([virtual-datasets.md](virtual-datasets.md)).

- `write_vzip`: writes a virtual dataset to a vzip archive ([convert.py](../python/src/refkv/convert.py)).
- `split_virtual_dataset`: a virtual dataset's bytes keys and reference keys, apart ([convert.py](../python/src/refkv/convert.py)).
- `consolidate`: writes Zarr consolidated metadata into the root `zarr.json` ([convert.py](../python/src/refkv/convert.py)).
- `read_at_open`: whether xarray reads a key when it opens the dataset ([convert.py](../python/src/refkv/convert.py)).

## `refkv.policy`

What a reader may resolve ([spec/refkv.md §6.7](../spec/refkv.md#67-reader-policy)).

- `Policy`: what a reader may resolve, and its resource limits ([spec/refkv.md §6.7](../spec/refkv.md#67-reader-policy)).
- `public_s3_url`: the public HTTPS URL of an `s3://` object ([virtual-datasets.md](virtual-datasets.md#publishing)).

## `refkv.errors`

The errors of reading a store ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)) and of zarrifying an input ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).

- `RefkvError`: the base of the six errors of reading a store ([spec/refkv.md §6.5](../spec/refkv.md#65-error-reporting)).
- `ArchiveError`: the store cannot be opened ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)).
- `EntryError`: a key's kind cannot be told, or its record breaks a rule of the binding ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)).
- `BodyError`: the bytes the store holds under a key cannot be read ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)).
- `PayloadError`: a reference payload is malformed ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)).
- `ResolutionError`: a range of a reference cannot be resolved ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)).
- `RequestError`: a request is invalid, or exceeds a resource limit ([spec/refkv.md §6.4](../spec/refkv.md#64-errors)).
- `Rejected`: the input is not one the profile accepts ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).
- `BudgetExceeded`: a `Rejected` of an input that passes a limit of refkv's budget, `limit` its name (refkv's own, such as `rows`, or a format's, `<profile>.<name>`), which a caller raises with `limits=` ([spec/zarrify.md §1.10](../spec/zarrify.md#110-limits)).
- `Failed`: refkv failed on an input it accepted, by no fault of the input ([spec/zarrify.md §1.2](../spec/zarrify.md#12-input)).
- `NoIrError`: an input whose run keeps no IR, which `refkv.build.read` cannot give ([build.md](build.md#reading-an-input)).

## `refkv.refstore`

The store in memory ([refstore.py](../python/src/refkv/refstore.py)).

- `ReferenceStore`: a store in memory, as `refkv.ReferenceStore` ([virtual-datasets.md](virtual-datasets.md#an-example-five-years-of-sea-surface-temperature)).
- `Summary`: what `ReferenceStore.save_vzip` wrote ([refstore.py](../python/src/refkv/refstore.py)).

## `refkv.vzip`

The ZIP binding ([spec/bindings/vzip.md](../spec/bindings/vzip.md)).

- `open`: a vzip archive, opened as a read-only store ([spec/bindings/vzip.md](../spec/bindings/vzip.md)).
- `VZipStore`: a vzip archive, opened as a read-only store ([spec/bindings/vzip.md](../spec/bindings/vzip.md)).
- `VZipWriter`: streams a vzip archive to a file ([spec/bindings/vzip.md](../spec/bindings/vzip.md)).

## `refkv.phkv`

The perfect-hash binding ([spec/bindings/phkv.md](../spec/bindings/phkv.md)).

- `open`: a phkv store, opened as a read-only store ([spec/bindings/phkv.md](../spec/bindings/phkv.md)).
- `PhkvStore`: a phkv store, opened as a read-only store ([spec/bindings/phkv.md](../spec/bindings/phkv.md)).
- `PhkvWriter`: writes a standalone phkv store to a file ([spec/bindings/phkv.md](../spec/bindings/phkv.md)).

## `refkv.compose`

Stores combined into new ones by their bounds, without copying data ([combining-stores.md](combining-stores.md)).

- `Key`: the bounds of one key ([combining-stores.md](combining-stores.md#bounds)).
- `KeyRange`: the bounds of the keys in a range ([combining-stores.md](combining-stores.md#bounds)).
- `Prefix`: the bounds of every key under a path ([combining-stores.md](combining-stores.md#bounds)).
- `ChunkBox`: the bounds of the chunks of an array in a box ([combining-stores.md](combining-stores.md#bounds)).
- `overlay`: one store answering each key from the last store whose bounds hold it ([combining-stores.md](combining-stores.md#operators)).
- `union`: `overlay`, where stores that share a key must answer it the same ([combining-stores.md](combining-stores.md#operators)).
- `mount`: a store under a path ([combining-stores.md](combining-stores.md#operators)).
- `map_keys`: a store with its keys renamed or dropped ([combining-stores.md](combining-stores.md#operators)).
- `shift_chunks`: the chunks of one array, moved ([combining-stores.md](combining-stores.md#a-stack)).
- `normalize`: a store as a valid Zarr hierarchy ([combining-stores.md](combining-stores.md#operators)).

## `refkv.uri`

URLs and local paths, as refkv names sources by them ([spec/refkv.md §5](../spec/refkv.md#5-source-table)).

- `path_reference`: the URI reference a source read from a local path is named by ([tiff-stack.md](tiff-stack.md#how-it-works)).
- `file_uri`: the `file:` URI of a local path ([spec/refkv.md §5](../spec/refkv.md#5-source-table)).
- `file_path`: the local path of a `file:` URI ([spec/refkv.md §5](../spec/refkv.md#5-source-table)).
- `resolve`: a URI reference resolved against a base ([spec/refkv.md §5](../spec/refkv.md#5-source-table)).
- `is_uri_reference`: whether a string is a URI reference ([spec/refkv.md §5](../spec/refkv.md#5-source-table)).
- `is_url`: whether a location is a URL, not a local path ([uri.py](../python/src/refkv/uri.py)).

## `refkv.formats.tiff.write`

The start of a TIFF file, written: its header and IFDs, which a reference follows with strips and
tiles from other files ([tiff-concat.md](tiff-concat.md#how-it-works)).

- `head`: a classic TIFF's or BigTIFF's header and IFDs, each IFD followed by its values that do not fit in an entry ([write.py](../python/src/refkv/formats/tiff/write.py)).
- `entry`: one IFD entry, its values packed in the file's byte order ([write.py](../python/src/refkv/formats/tiff/write.py)).
- `Entry`: an IFD entry as `head` takes it: tag, field type, count and the values' bytes ([write.py](../python/src/refkv/formats/tiff/write.py)).

## Entry points

The groups the distribution `refkv` declares entry points in ([python/pyproject.toml](../python/pyproject.toml)).
`tools/profiles.py` writes the last three from the modules that define them.

- `console_scripts`: `refkv`, the command line, `refkv zarrify <input> <out.vzip>` ([zarrify/README.md](zarrify/README.md#two-ways-to-run-it)).
- `zarr.codecs`: the codecs refkv's archives name that zarr-python and imagecodecs-zarr do not provide, which zarr loads by name ([zarrify/README.md](zarrify/README.md#formats)).
- `zarr.data_type`: the data types refkv's archives name that zarr-python does not provide ([dtypes.py](../python/src/refkv/zarr/dtypes.py)).
- `refkv.layouts`: the layouts a call may name: refkv's own `refkv.convention`, the experimental `refkv.experimental-virtualizarr`, the examples, and any plugin's ([layout-plugins.md](layout-plugins.md#a-plugin)).
