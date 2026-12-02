# refkv: reference-aware key-value storage

refkv presents image files and chunked array stores in
[about two dozen formats](docs/zarrify/README.md#formats) as Zarr hierarchies
whose chunks are references to the original bytes, without copying them. It
**zarrifies** a TIFF slide, an ND2 or CZI file, an HDF5 file or an N5 store
from Python or in the browser, and saves the result as one small archive.

> [!CAUTION]
> This project is almost entirely vibe-coded. It is intended for personal use,
> and as a proof of concept. If you need virtual Zarr datasets, use
> [Icechunk](https://icechunk.io/) or [kerchunk](https://github.com/fsspec/kerchunk).
> refkv is released on [PyPI](https://pypi.org/project/refkv/) as 0.x versions,
> with no support; until 1.0 the specification and the zarrified layouts can
> change without regard for existing archives.
>
> The current goal of this package is **capability demonstration**, not code quality. Do not expect the internals to express anything except
> the minimum needed to satisfy the design requirements. If this package demonstrates real utility,
> then the design practice will transition from pure velocity to a slower, more methodical pace.
>
> If this package looks like it could be useful to you, let us know with a GitHub star or an issue expressing features you use / need. That's
> an actionable signal we can use to re-orient development.

## Zarrify a file

```bash
pip install "refkv[images]"   # or refkv[media] for audio and video files
```

```python
import zarr
import refkv.zarr
from refkv.zarrify import zarrify

store = zarrify("https://openslide.cs.cmu.edu/download/openslide-testdata/Aperio/CMU-1-Small-Region.svs")
image = zarr.open_group(refkv.zarr.store(store), mode="r")["0"]  # the full-resolution level
image.shape                   # (3, 2967, 2220)
tile = image[:, :512, :512]   # reads and decodes only the JPEG tiles it covers
store.save_vzip("slide.vzip") # the hierarchy as one vzip archive, about 30 KB
```

`zarrify` reads the file's structure (its headers and indexes), not its data.
A Rust core does the work, natively from Python and as WebAssembly in the
browser. [docs/zarrify/](docs/zarrify/README.md) lists the formats, each with a page
(`formats/<format>/docs/README.md`): what you get, how to run it, and what is not supported.

**[Try the live demo](https://d-v-b.github.io/refkv-demo/image-to-zarr/)**: paste the URL
of a remote image file or store, and the browser zarrifies it and shows it in Neuroglancer
(or, for a Sentinel-2 product, on a map).

## Virtual datasets

For netCDF, HDF5 and the other files
[VirtualiZarr](https://virtualizarr.readthedocs.io/) reads,
`refkv.ReferenceStore.from_virtualizarr(vds)` turns a virtual dataset into a
store that xarray opens, through `refkv.zarr` with the `zarr` extra
([docs/virtual-datasets.md](docs/virtual-datasets.md) has a runnable example).

## The model

Underneath, the repository defines a value type, and two implementations of it, at different levels of abstraction:

**refkv** is a __reference value type__ for key-value storage:
a value is either bytes or a reference to byte ranges of other objects, such
as the chunks inside HDF5, netCDF or TIFF files. The model is specified
without a backend ([spec/refkv.md](spec/refkv.md)), so any key-value store
that can tell bytes from references can hold such a store.

**vzip** is refkv's binding to a plain ZIP archive
([spec/bindings/vzip.md](spec/bindings/vzip.md)). A vzip archive holds regular
files and refkv references, which can point to byte ranges in external objects,
and a vzip reader resolves those references before returning bytes. Every
zarrified hierarchy above is saved as one.

**phkv** is a second implementation of `refkv`, in draft ([spec/bindings/phkv.md](spec/bindings/phkv.md)):
a refkv store kept in one file with a perfect hash of its keys, so that a lookup
reads a few ranges of it however many keys it holds. It can also sit inside a vzip
archive, which keeps the archive readable by ZIP tools.

| | vzip | phkv, standalone | phkv, hybrid |
|---|---|---|---|
| the file is | a ZIP archive | a phkv store | a ZIP archive with a phkv store inside |
| read by ZIP tools | yes | no | yes |
| read by vzip readers | yes | no | yes, unchanged |
| finding a key | bisect a page index and scan one page (about 64 KiB), or read the whole central directory | hash the key, read a 12-byte slot, read one record | as phkv readers do, or as vzip readers do |
| opening plus the first key | 4 requests | 3 requests (about 516 KiB read) | per reader |
| size, 100,000 single-range references | about 120 bytes per key | about 40 bytes per key | about 160 bytes per key |
| bytes values | stored or DEFLATE | none, DEFLATE or Zstandard; small values inline in the record | stored or DEFLATE |
| per-key properties | none | typed columns (`mtime`, `mode`, `media_type`, your own) | for phkv readers |
| reserved names | `__vz__/` | none | `__vz__/` |
| reference payload limit | 65,519 bytes | 16 MiB | 65,519 bytes |
| Python | `refkv.vzip`, `store.save_vzip(path)` | `refkv.phkv`, `store.save_phkv(path)`, `refkv.open(url, binding="phkv")` | not yet |
| status | provisional, with a conformance suite | draft | draft |

The sizes and request counts are the reference writers' and readers' on the same store
([spec §16.3](spec/bindings/phkv.md#163-comparison-with-the-zip-binding-informative), [benchmarks](rust/refkv-phkv/bench/RESULTS.md)).
Write vzip for the widest compatibility, and when ZIP tools or vzip-only readers will read it. Write phkv
for the smallest file and the fewest requests per lookup, when every reader knows phkv; the hybrid
keeps both kinds of reader working, at the largest size.

The code in this repository exercises the model by writing vzip archives, and phkv stores from Python and Rust.

## Documentation

[docs/](docs/README.md) is for users: installing, the live demos, and a page
per format; [docs/contributing/](docs/contributing/adding-a-format.md) is for contributors, starting
with adding a format. [python/README.md](python/README.md) lists the extras and the
platforms with wheels, and [js/README.md](js/README.md) covers the browser code.

The documentation site, <https://d-v-b.github.io/refkv/>, renders docs/ and spec/ with the pages
that list every format, which are made from the profile registry when the site is built
(`just docs`, [docs-site/conf.py](docs-site/conf.py)).

## Layout

Specifications, documentation and design notes are organized by component;
code is organized by language.

| directory | holds |
|---|---|
| [spec/](spec/) | the specifications: the reference value type ([refkv.md](spec/refkv.md)), its ZIP binding ([bindings/vzip.md](spec/bindings/vzip.md)), and the draft perfect-hash binding ([bindings/phkv.md](spec/bindings/phkv.md)), with their revision log ([REVISIONS.md](spec/REVISIONS.md)), zarrification ([zarrify.md](spec/zarrify.md)), the conventions every zarrified hierarchy shares ([conventions.md](spec/conventions.md)), how the IR describes the arrays a source stores ([stored-array.md](spec/stored-array.md)), one document per format with its Zarr convention and its profile (`<format>/spec.md` under [formats/](formats/), its schema `<format>/schema.json` beside it), the wire schema ([proto/](spec/proto/)), and earlier revisions (git tags, listed in [design/HISTORY.md](design/HISTORY.md)) |
| [docs/](docs/README.md) | user documentation: [virtual datasets with xarray](docs/virtual-datasets.md), [combining stores](docs/combining-stores.md), [a stack of TIFF files](docs/tiff-stack.md), and a page per format (`formats/<format>/docs/README.md`), listed in [docs/zarrify/](docs/zarrify/README.md); and the contributor guide, [docs/contributing/adding-a-format.md](docs/contributing/adding-a-format.md) |
| [design/](design/) | design notes and studies: [ARCHITECTURE.md](design/ARCHITECTURE.md), [FINDINGS.md](design/FINDINGS.md), [PITCH.md](design/PITCH.md), [COMPARISON.md](design/COMPARISON.md), [THIRD_PARTY_READERS.md](design/THIRD_PARTY_READERS.md) (third-party readers as format parsers), the techniques the formats share ([TECHNIQUES.md](design/TECHNIQUES.md)), the IR notes ([IR_NOTES.md](design/IR_NOTES.md)), the plans that are no one format's (`plans/`), proposals, and the experiment scripts the notes cite |
| [python/](python/) | the Python distribution `refkv` ([pyproject.toml](python/pyproject.toml)): the package (`python/src/refkv`, with the ZIP binding in `refkv.vzip`), its tests (`python/tests`) and its [release process](python/RELEASING.md); the root `pyproject.toml` is a uv workspace over it, with the repository's development tools |
| [js/](js/README.md) | the TypeScript library (`js/src`) and its Node tests (`js/test`), but for those a format's directory holds |
| [demo/](demo/) | the browser demo, which `just js::build` bundles with the library and `demo/pages.sh` publishes to https://d-v-b.github.io/refkv-demo/ |
| [rust/refkv-core](rust/refkv-core/) | the Rust core: the format parsers, the IR, the projections and the read planner, built for Python (through the bindings in [rust/refkv-python](rust/refkv-python/)) and for the browser (wasm32) |
| [rust/refkv-python](rust/refkv-python/) | the core's Python bindings, which the `refkv` wheel builds in as the module `refkv._core` (`manifest-path` in [python/pyproject.toml](python/pyproject.toml)) |
| [formats/](formats/) | a directory per format: its registry entry (`profile.json`), its document (`spec.md`), and its other files, among them the synthetic test inputs every implementation shares (`fixtures/`) and their generators (`generators/`), its Python tests (`tests/`), its Node tests and its check of the browser code's output against an independent reader (`js/`), the prose of its source model, the IR's elements its parser reaches (`source-model.md`), and, where one was written, the plan that preceded its document (`plan.md`) |
| [conformance/](conformance/) | the conformance harnesses: [vzip/](conformance/vzip/HARNESS.md) for the vzip binding, [phkv/](conformance/phkv/HARNESS.md) for the draft phkv binding (`just conformance-phkv`), [zarrify/](conformance/zarrify/HARNESS.md) for zarrification (with the frozen reference implementations, Python and TypeScript), and the agent-written independent implementations ([impls/](conformance/impls/README.md)) |

`just` lists the recipes: `just test` (Python), `just python::build` (a wheel), `just js::test` (Node),
`just ir-test` (Rust), `just compare` and `just compare-mutants` (the
zarrifiers against the frozen reference), `just conformance` (the vzip
binding's independent implementations).

## Development

[pixi.toml](pixi.toml) declares the whole toolchain, and [pixi.lock](pixi.lock) pins it for Linux,
macOS and Windows: Rust with its wasm32 standard library, Python and uv, Node, binaryen's
`wasm-opt` and `just`. CI installs the same environment ([.github/actions/setup](.github/actions/setup/action.yml)),
so a recipe that passes in it passes in CI. With [pixi](https://pixi.sh) installed, enter it and
run recipes:

```bash
pixi shell
```

```bash
just preflight
```

or run one recipe without entering it, `pixi run just test`. Inside, uv builds the Python
environment (`.venv`, from `uv.lock`) with pixi's Python, and `npm ci` in `js/` installs the browser
code's packages. Since pixi's environment is active too, name `.venv` in a `uv pip` command
(`uv pip install --python .venv ...`), or it installs into pixi's. `pixi run -e node-newest just js::test` runs the browser code's tests on the newest
Node; the default environment has the oldest that `js/package.json` allows. To change a tool's
version, change `pixi.toml` and run `pixi lock`. Release wheels are the one exception: maturin
builds them in PyPA's manylinux containers ([release.yml](.github/workflows/release.yml)).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option. This covers the specification, the schema, and all code in
this repository.

Unless you explicitly state otherwise, any contribution you intentionally
submit for inclusion in this repository, as defined in the Apache-2.0
license, is dual licensed as above, without any additional terms or
conditions.

### Third-party data

Some files in `design/experiments/out/` derive from IDR study
[idr0096](https://doi.org/10.17867/10000170), "Quantification of Bone Marrow
Compartments in Histological Sections" (Tratwal et al.,
[doi:10.3389/fendo.2020.00480](https://doi.org/10.3389/fendo.2020.00480)),
licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/):

- `idr0096_4000_d11_m5_LT_2.vzip` and `ng_idr/idr0096_4000_d11_m5_LT_2_unpinned.vzip`
  (generated by `just archives-idr`, not version-controlled) embed the image's
  OME-XML metadata;
- the screenshots in `ng_idr/` and `web_demo/` show the image.

`just archives-nd2` writes zarrifications of public Nikon ND2 files from the
BioImage Archive and Zenodo, some under CC BY 4.0, to `design/experiments/out/nd2/`;
its [README](design/experiments/out/nd2/README.md) credits each source.

These files are not covered by the licenses above.
