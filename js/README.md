# refkv in the browser

refkv defines reference semantics for key-value storage: a value is either bytes or a reference to
byte ranges of other objects ([spec/refkv.md](../spec/refkv.md)), and vzip is
its single-file binding. This package reads and writes vzip archives
([spec/bindings/vzip.md](../spec/bindings/vzip.md)) in the browser and in Node.

A service worker that turns a remote image file or store of any format of
[docs/zarrify/README.md](../docs/zarrify/README.md#formats) (a store: a
URL ending in `/`), or a `.vzip` archive, into a plain HTTP Zarr store,
without a server and without copying pixel data:

1. A page asks for `<scope>vz/image/<id>/zarr.json`, where `<id>` is the
   base64url encoding of the file's or store's URL.
2. The service worker reads the file's structure with a few range requests
   (batched by the Rust core's read planner) and
   writes a vzip archive by [spec/zarrify.md](../spec/zarrify.md), which it
   saves in Cache Storage ([Limits](#limits)): an
   OME-NGFF 0.5 dataset (or, for a store, its Zarr v3 hierarchy; for SAFE,
   a GeoZarr hierarchy) whose chunks are references to the source's tiles,
   frames, strips, subblocks or chunk objects. The
   format is detected from the file's first bytes, or from the objects at a
   store's root (`vz/tiff/<id>/` accepts TIFF only).
3. It answers every request under that URL from the archive. Metadata comes
   from the archive; a chunk request becomes one range request to the file.

Any Zarr reader on the same origin can then use the URL; it needs no refkv
support. The archive itself can be downloaded from
`<zarr url>__vz__/archive.vzip`. Existing archives are served the same way
from `<scope>vz/archive/<id>/`.

## Use

```js
import { registerVzipWorker, imageZarrUrl, archiveDownloadUrl } from "./src/client.ts";

const prefix = await registerVzipWorker("/vzip-sw.js"); // waits until the page is controlled
const zarr = imageZarrUrl(prefix, "https://example.org/slide.ome.tiff"); // or an .nd2
// e.g. in Neuroglancer: `${zarr}|zarr3:`
```

A request waits at most a minute (`pendingAfter` in `makeHandler`; 60 s in
`src/sw.ts`) for an archive that is still being zarrified, since Chrome fails a
request its worker has not answered in 5 minutes. It is then answered `503`
with the header `X-Vzip-Pending: 1` and `Retry-After: 0`; the zarrify goes on,
and the same request, made again, waits for it again. `fetchWorker(url,
init)` (from `src/client.ts`) is `fetch` that asks again until the answer is
not pending; a Zarr reader that does not retry a 503 should be given the first
request through it:

```js
import { fetchWorker } from "./src/client.ts";

const r = await fetchWorker(`${zarr}zarr.json`); // waits however long the zarrify takes
```

Every response of the worker carries `X-Vzip-Worker: 1`. A `502` for a
request that got no response says why in `X-Vzip-Error`, where the browser
can tell: `cors` (the server answers, but its CORS headers do not let this
site read the response), `unreachable` (the host does not answer at all), or
`mixed-content` (an `http://` URL read from an `https://` page). The demo
shows each with what to do about it, and, for `cors`, its Python script,
which CORS does not restrict.

Build and run the demo, which also serves the Neuroglancer fork
(https://github.com/d-v-b/neuroglancer, branch `vzip`) at `/neuroglancer/`.
The fork is read from `$NEUROGLANCER`, by default a clone next to this
repository, built with `npm run build`. The build needs the Rust core's
wasm32 module, so a Rust toolchain with the `wasm32-unknown-unknown` target
(`just js::build` builds it first; `node build.mjs` alone stops if it is
missing):

```bash
(cd js && npm install)
just js::build
node demo/serve.mjs 8080
```

The demo opens images in Neuroglancer, and Sentinel-2 SAFE products on a map
(`map.html`: OpenLayers' GeoZarr source, with zarrita's registry given an
`imagecodecs_jpeg2k` codec that decodes with the fork's JPEG 2000 wasm
module, which the build copies from `$NEUROGLANCER`). An image whose
metadata has no usable contrast window gets one sampled from a chunk of its
coarsest level (`demo/contrast.ts`), decoded in the page, JPEG 2000 and
JPEG XR chunks with the fork's wasm modules.

The demo's Neuroglancer link for a file or store reads through the service
worker, so it opens only on the demo's origin. The link for a `.vzip` input
names the archive instead, `<archive url>|vzip:<path>|zarr3:`: host an
archive the demo downloaded (on a server that allows cross-origin reads) and
open its URL in the demo, and the link opens in any deployment of the fork,
with no service worker. The fork's `vzip:` adapter checks the archive's pins
where the response shows their headers, and skips those a cross-origin
server hides ([spec/refkv.md §6.7](../spec/refkv.md#67-reader-policy), rule 7).

Live demo: https://d-v-b.github.io/refkv-demo/image-to-zarr/ (formerly at https://d-v-b.github.io/vzip-demo/, whose links now redirect). `demo/pages.sh`
publishes it, with the Neuroglancer build, to its own directory of the demo
site (the `gh-pages` branch of `d-v-b/refkv-demo`, which hosts each refkv demo
in a directory and lists them at https://d-v-b.github.io/refkv-demo/).

### The phkv variant

`REFKV_FORMAT=phkv node build.mjs` builds the same demo into `dist-phkv/`, with a service worker
that writes the archives it zarrifies as standalone [phkv](../spec/bindings/phkv.md) stores (the
draft perfect-hash binding) instead of vzip archives, and a page whose text says so.
`REFKV_FORMAT=phkv demo/pages.sh phkv-image-to-zarr [remote url]` publishes it to a directory of its
own beside the vzip demo. Its worker's saved archives are kept under their own cache prefix
(`refkv-phkv-archives-`), since the workers of one origin share Cache Storage.

The format is in `src/phkv.ts` (a writer, and `PhkvArchive`, a reader that finds a key through the
perfect hash in one hop, in `src/ptrhash.ts` and `src/xxh64.ts`), a TypeScript port of
`rust/refkv-phkv`, which reads what it writes and which it reads. `openArchive` opens whichever of
a phkv store and a vzip archive its bytes are, so the `archive/` route of the worker serves both by
URL. What it does not do yet:

- **Zstandard.** It reads codecs 0 (none) and 1 (DEFLATE), and writes codec 0. Rust's writer
  defaults to Zstandard for its sections, so a store written by `vzip convert --format phkv` does
  not open here yet (it is refused with an archive error that names the codec).
- **The hybrid profile**, and PROPERTY sections (skipped).
- **Neuroglancer links to share.** The fork's `vzip:` adapter reads vzip archives, so a phkv store
  has no link that opens in any deployment: the demo's link for one is the worker's, which opens
  only on its origin. Python's `refkv` does not read phkv stores either, so the demo shows no Python
  script for a `.phkv` input.

## What is supported

The rules are [spec/zarrify.md](../spec/zarrify.md)'s profiles, one per
format (the table in [docs/zarrify/README.md](../docs/zarrify/README.md#formats)
links each). Every format is zarrified by the
Rust core (`rust/refkv-core`) built for wasm32: `src/zarrify/ir/` performs the
requests its read planner asks for (several at once, multi-range ones under
Node), under the reader policy, and writes its output. `just js::wasm` builds
the module, which `just js::build` copies to `dist/refkv_core.wasm` (beside the
service worker, which fetches it) and which the Node tests and CLIs read from
cargo's target directory (or `$REFKV_CORE_WASM`). It also builds refkv-uri's
own small module (`rust/refkv-uri-wasm`, `refkv_uri.wasm`), by whose rules
`src/uri.ts` validates and resolves every URI reference: `just js::build` inlines
it into each bundle, so that reading an archive needs no request for it, and
the Node tests read it from cargo's target directory (or `$REFKV_URI_WASM`).
`src/zarrify/store.ts` holds
the store machinery (the listing, the object and JSON readers). The TypeScript
zarrifiers the core replaced are kept, frozen, in `conformance/zarrify/reference/ts/` (with CLIs
`conformance/zarrify/reference/ts/virtualize.ts` and `virtualize_file.ts`), for
comparisons. The Python implementation (`python -m refkv.zarrify`)
produces equivalent archives; `conformance/zarrify/compare.py` checks that.

A file or a store at an http(s) URL is read under the reader policy (spec/refkv.md
[§6.7](../spec/refkv.md#67-reader-policy)), a store's listing, object reads and redirects included: loopback,
private, link-local and other special hosts are refused unless the caller
opts in (`allowPrivateHosts`, given to `openHttpSource`, `openHttpStore` or
`zarrifyStore`; `--allow-private-hosts` in the Node CLIs). Each source pins its size, and the input file's its ETag when every
response exposed the same strong one.

The browser runs the same Rust core as Python, so a file format gives the same hierarchy,
and refuses the same inputs (with HTTP 422), in both. What each format gives, and what it
refuses, is in the format's own page, `docs/zarrify/<format>/README.md` ("What you get" and
"Supported and not supported", with "In the browser" where there is more to say; the index is
[docs/zarrify/README.md](../docs/zarrify/README.md#formats)).

N5, Zarr v2 and OME-Zarr 0.4 stores (a URL ending in `/`, listed with S3 ListObjectsV2):

- Every group and array of the store under that URL, as a Zarr v3 hierarchy
  at the same paths; each chunk is the whole chunk object, one url source per
  chunk, so the archive grows with the number of chunks.
- N5: datasets through the `n5_default` codec (raw, gzip, zlib, zstd and
  blosc blocks, truncated or padded at the edges); COSEM and n5-viewer
  multiscale metadata as OME-NGFF 0.5.
- Zarr v2: C and F order, either separator, numeric and bool types in either
  byte order, zlib, gzip, zstd and blosc; attributes copied unchanged.
- OME-Zarr 0.4 (a Zarr v2 store whose root declares OME-NGFF 0.4): migrated to
  OME-Zarr 0.5 without copying data. The arrays and chunks are the Zarr v2
  profile's; images, labels, plates, wells and bioformats2raw collections are
  checked against OME-NGFF 0.4 and their metadata rewritten as 0.5 (under
  `ome`, with `dimension_names` on every level).

Not supported, and refused with HTTP 422: stores without a listing (a plain
web server), N5 lz4, xz, bzip2 and jpeg blocks, Zarr v2 filters, lz4 and other
compressors, string, object, structured, complex and date-time types, and
OME-Zarr 0.4 stores that break a rule of OME-NGFF 0.4 that 0.5 also has.
A store that lists more than 100000 objects is refused with HTTP 507 (a
limit of this implementation, [spec/zarrify.md Appendix A](../spec/zarrify.md#appendix-a-conformance)).

## What a read sends

- **Sources are read anonymously.** The reader fetches a store's `url` sources with
  `credentials: "omit"`, so a source on the page's own origin gets no cookies or HTTP
  authentication. Under the browser's default (`same-origin`), a store at
  `https://app.example/data/x.vzip` could name `https://app.example/api/export` as a source, and
  the reader would read it with the user's session and hand the bytes to whoever reads the store.
  An application whose sources need the user's session sets the unsafe
  `allowSourceCredentials: true` in its reader policy (`Policy` in `src/archive.ts`). The
  archive's own URL, and the files and stores the worker zarrifies, are the application's choice,
  and are fetched with the browser's default; the sources of an archive the worker zarrifies are
  still read anonymously, so an input behind the page's login needs `allowSourceCredentials` in
  the handler's `policy`.
- **Cross-origin isolation.** On a cross-origin-isolated page (`Cross-Origin-Embedder-Policy:
  require-corp`), every cross-origin source must send `Cross-Origin-Resource-Policy:
  cross-origin` or allow the page by CORS, which range reads need anyway.
- **Servers can refuse.** The browser sends `Sec-Fetch-Site` (`same-origin`, `same-site` or
  `cross-site`) and, on a CORS request, `Origin` with every read, so a source server can refuse
  cross-site range reads itself, whatever the reader's policy.
- **The Rust core does no I/O.** The wasm module (`wasm32-unknown-unknown`) has no file or
  network access of its own: every URL it asks for is fetched by the JavaScript host, which checks
  it with `checkPolicy` first.

## Limits

- **Same origin only.** A service worker only controls pages from its own
  origin, so the viewer must be served from the same origin as the worker.
  A link to share names a hosted archive instead (see the demo, above).
- **Codecs are the viewer's job.** The chunks are the source's own bytes: a
  TIFF's JPEG or JPEG 2000 tiles, an MP3, FLAC or MP4 file's frames
  (`refkv.stream`), a GRIB message (`refkv.grib`), an N5 block
  (`n5_default`). The Neuroglancer fork decodes these, `imagecodecs_jpeg2k`
  and refkv's own codecs included (but not `numcodecs.zlib`, an HDF5 file's
  deflated datasets); other viewers need their own decoder for each.
- **Few ETag pins.** Every source pins its size, but an ETag only when the
  server exposes it to scripts, which cross-origin servers rarely do (nor
  `Last-Modified` or `Content-Range`). For the same reason, a 206 response
  with no visible `Content-Range` is accepted when its body has the
  requested length (see `src/http.ts`).
- **Saved per build.** The archives the worker zarrifies are saved in Cache
  Storage, so a worker the browser stopped serves them again without
  zarrifying. A cache holds the 16 archives saved last, at most 1 GiB in all,
  and is named for the worker's build: a new build drops the older builds'
  caches. A saved archive is dropped when a read finds that its source changed
  (its size or ETag pin fails; the read answers 502), and the next request
  zarrifies the input again (`src/sw.ts`).
- **No page index.** The writer does not write a page index, and the reader
  holds the whole archive in memory.

## Tests

```bash
node --test js/test/                                        # unit tests
uv run python js/conformance/run_write.py /tmp/vzip-write   # the kit's write cases
just verify                                                 # every format's fixtures vs an independent reader
uv run python js/test/<format>/verify.py                    # one format's (`just verify-of <format>`)
uv run python conformance/zarrify/compare.py /tmp/vcmp    # reference vs Python vs browser zarrifier
node demo/e2e.mjs <image file url> <out dir>             # demo + Neuroglancer, and a shared archive, in Chromium
node demo/e2e_examples.mjs <out dir> [example id …]      # every demo example, with its viewer
```

- `run_write.py` checks every unpaged write case with `conformance/vzip/validate.py`
  and the reference reader, plus an unpaged archive of 70,000 entries and every
  invalid description.
- `<format>/verify.py` zarrifies each of the format's fixtures with the browser code and
  compares what zarr-python reads through the reference implementation (`python/src/refkv`)
  with an independent reader of the format; its docstring says which reader, and what else it
  checks (such as the rebuild of the file from the archive's IR mirror, byte for byte).
- `compare.py` runs three zarrifiers (`ref`, the frozen reference, which
  a format added since the core, such as MRC, does not have; `py`, the
  Python command; `web`, this code under Node) on the synthetic files, every
  OME-TIFF of IDR idr0096 and the public files of every format
  (`conformance/zarrify/corpus_*.txt`), and compares their outputs
  ([HARNESS.md](../conformance/zarrify/HARNESS.md)).
- The verify scripts and `compare.py` serve fixtures from 127.0.0.1, so they
  run the zarrifiers with private hosts allowed.
