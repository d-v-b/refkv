// refkv's zarrifier for a host that reads the input itself, such as a viewer's worker (the
// Neuroglancer fork's `refkv:` kvstore), and the decoders of the `refkv.fits_tiles` and
// `refkv.grib` codecs, all the Rust core's: the input file, read through the host's own reads, or
// the store at an http(s) URL, zarrified by the Rust core (spec/zarrify.md
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md>) and written as a vzip archive
// (spec/refkv.md <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md>), which the host reads
// as any other. build.mjs bundles this module, with what it imports, as refkv_embed.js, beside
// refkv_core.wasm; the host says where that is with `setIrWasmUrl`, or
// gives the module itself with `setIrWasmModule`.

import { checkPolicy, type Policy, RefkvError } from "./archive.ts";
import { getScheme } from "./uri.ts";
import { zarrifySource, zarrifyStore } from "./zarrify/index.ts";
import { readerSource, type RangeSource } from "./zarrify/ir/source.ts";
import { ir, out, put } from "./zarrify/ir/wasm.ts";
import { type ArchiveDesc, writeVzip } from "./writer.ts";

export { setIrWasmModule, setIrWasmUrl } from "./zarrify/ir/wasm_browser.ts";

/** A file the host reads: its URL (recorded as the archive's source), its size, and its bytes. */
export interface FileInput {
  url: string;
  size: number;
  /** Exactly `length` bytes at `offset`. */
  read(offset: number, length: number): Promise<Uint8Array>;
  /** For a VSI or NRRD input: the file `key` beside it (relative to its directory), or undefined
   * when there is none. */
  open?(key: string): Promise<Omit<FileInput, "url" | "open"> | undefined>;
}

export interface EmbedOptions {
  /** Record each source's size (spec/refkv.md §5
   * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>), default true. A
   * reader that cannot check a pin of a source refuses it, so a host whose reader checks none
   * for its source's scheme leaves them out. */
  pins?: boolean;
  /** The reader policy a store URL is listed and read under, and the archive's sources are
   * checked against (spec/refkv.md §6.7
   * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>; default: private
   * and special hosts refused). */
  policy?: Policy;
  /** What a file input may read besides itself through its `open` (spec/zarrify.md §1.9
   * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>):
   * URLs, each the input URL's directory (the default) or a file or directory below it; `[url]`
   * reads the input alone, and rejects one that needs another file. */
  scope?: readonly string[];
}

export interface Zarrified {
  /** The vzip archive. */
  archive: Uint8Array;
  /** The profile that zarrified the input (`summary.format`, for the Rust core's own choice). */
  format: string;
  summary: object;
}

const READS_AT_ONCE = 8;

function unpinned(desc: ArchiveDesc): void {
  desc.sources = desc.sources.map(({ size: _size, etag: _etag, modifiedNotAfter: _m, ...s }) => s);
}

/** Checks every absolute url source of `desc` against the reader policy `policy` (spec/refkv.md
 * §6.7 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>), as the Python
 * host and the CLI check a store before they save it: a source a reader under the policy could not
 * read refuses the whole archive (a resolution error, `RefkvError`), and none is written. A
 * relative source names a file beside the archive, which its reader resolves. */
function checkSources(desc: ArchiveDesc, policy: Policy): void {
  const urls = desc.sources.flatMap((s) => (s.url !== undefined && getScheme(s.url) !== undefined ? [s.url] : []));
  const refused: string[] = [];
  for (const url of urls) {
    try {
      checkPolicy(policy, url, url);
    } catch (e) {
      if (!(e instanceof RefkvError)) throw e;
      refused.push(e.message);
    }
  }
  if (refused.length) {
    throw new RefkvError("resolution", `not writing the archive: the reader policy given refuses ${refused.length} of its ` +
      `${desc.sources.length} sources, so a reader could not read them. The first: ${refused[0]}`);
  }
}

/** Zarrifies the file `input`, or the store at `input` (an http(s) URL whose path ends in
 * `/`, listed and read by refkv under `options.policy`), and writes its vzip archive. */
export async function zarrifyToArchive(input: FileInput | string, options: EmbedOptions = {}): Promise<Zarrified> {
  let desc: ArchiveDesc & { format: string; summary: object };
  if (typeof input === "string") {
    desc = await zarrifyStore(input, { policy: options.policy ?? {} });
  } else {
    const source: RangeSource = readerSource((o, n) => input.read(o, n), input.size, { concurrency: READS_AT_ONCE });
    const open = input.open;
    desc = await zarrifySource(input.url, source, {
      ...(options.scope !== undefined ? { scope: options.scope } : {}),
      ...(open ? {
        open: async (key: string) => {
          const file = await open(key);
          return file && readerSource((o, n) => file.read(o, n), file.size, { concurrency: READS_AT_ONCE });
        },
      } : {}),
    });
  }
  checkSources(desc, options.policy ?? {});
  if (options.pins === false) unpinned(desc);
  const { format, summary } = desc;
  return { archive: await writeVzip(desc), format: (summary as { format?: string }).format ?? format, summary };
}

/** Decodes a chunk of the `refkv.fits_tiles` codec (spec/zarrify/fits.md §3.3
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/fits.md#33-tile-compressed-images>)
 * with the codec's `configuration` into the pixels of the chunk shape `shape`, little-endian
 * values of the array's data type, as the Rust core decodes it (refkv.zarr's codec too). */
export async function decodeFitsTiles(chunk: Uint8Array, configuration: unknown, shape: number[]): Promise<Uint8Array> {
  const w = await ir();
  const config = new TextEncoder().encode(JSON.stringify(configuration));
  const dims = new Uint8Array(shape.length * 8);
  shape.forEach((n, i) => new DataView(dims.buffer).setBigUint64(i * 8, BigInt(n), true));
  const pc = put(w, chunk);
  const pg = put(w, config);
  const ps = put(w, dims);
  try {
    const n = Number(w.vz_fits_tiles_decode(pc, chunk.length, pg, config.length, ps, shape.length));
    if (n < 0) throw new Error(`refkv.fits_tiles: ${new TextDecoder().decode(out(w, -n))}`);
    return out(w, n);
  } finally {
    w.vz_free(pc, chunk.length);
    w.vz_free(pg, config.length);
    w.vz_free(ps, dims.length);
  }
}

/** Decodes a chunk of the `refkv.grib` codec (spec/zarrify/grib.md §3.4
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify/grib.md#34-the-codec-refkvgrib>), a GRIB
 * message, with the codec's `configuration` into the values of the chunk shape `shape` (its
 * field's grid), NaN where missing, as the Rust core decodes it (refkv.zarr's codec too):
 * binary64, rounded to nearest for a `float32` array. */
export async function decodeGrib(
  chunk: Uint8Array,
  configuration: unknown,
  shape: number[],
  dataType: "float64" | "float32" = "float64",
): Promise<Float64Array | Float32Array> {
  const w = await ir();
  const config = new TextEncoder().encode(JSON.stringify(configuration ?? {}));
  const dims = new Uint8Array(shape.length * 8);
  shape.forEach((n, i) => new DataView(dims.buffer).setBigUint64(i * 8, BigInt(n), true));
  const pc = put(w, chunk);
  const pg = put(w, config);
  const ps = put(w, dims);
  try {
    const n = Number(w.vz_grib_decode(pc, chunk.length, pg, config.length, ps, shape.length));
    // the core's messages start with "refkv.grib: "
    if (n < 0) throw new Error(new TextDecoder().decode(out(w, -n)));
    const bytes = out(w, n);
    const values = new Float64Array(n / 8);
    new Uint8Array(values.buffer).set(bytes);
    return dataType === "float32" ? Float32Array.from(values) : values;
  } finally {
    w.vz_free(pc, chunk.length);
    w.vz_free(pg, config.length);
    w.vz_free(ps, dims.length);
  }
}
