// Zarrifying a file with the Rust core (rust/refkv-core; the file profiles of the registry,
// formats/<name>/profile.json, whose names are the `IrFormat`s): its
// parser, read planner and image projection run in WebAssembly;
// this host performs the requests a run asks for (`RangeSource`) and turns its
// output (`Out::encode`) into the writer's archive description. The twin of
// `new_run` and `drive` in python/src/refkv/host/planner.py.

import type { Range, Source } from "../../protobuf.ts";
import type { ArchiveDesc, EntryDesc } from "../../writer.ts";
import { ImageError } from "../common.ts";
import type { Profile } from "../profiles.ts";
import type { RangeSource, Span } from "./source.ts";
import { ir, type IrExports, out, put, rule } from "./wasm.ts";

/** The formats of the core's file runs (`Format::from_name` in rust/refkv-core/src/formats/mod.rs): the
 * names of the registry's file profiles, `FILE_FORMATS`. (`vsi`, `nrrd` and `grib` are sniffed as
 * files but zarrified by the store run of vsi.ts; their file runs only reject.) */
export type IrFormat = Profile;

export interface IrOutput extends ArchiveDesc {
  format: IrFormat;
  /** The projection's summary, with the planner's counts (`planner`) and the IR's size. */
  summary: Record<string, unknown>;
}

const utf8 = new TextEncoder();
const text = (b: Uint8Array) => new TextDecoder().decode(b);

/** The run's error (a negative result: minus its message's length): an ImageError for a
 * rejection of the file, or a plain Error for a failure of refkv's (`vz_failed`: a bug, or a
 * payload over the limit only with its checksums), which is no rejection. */
export function rejection(w: IrExports, r: number): Error {
  return w.vz_failed() !== 0 ? new Error(text(out(w, -r))) : new ImageError(text(out(w, -r)));
}

/** A file that names siblings (spec/zarrify.md §1.9
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>): the
 * caller starts over with a store run of the format. */
export class NamesSiblings extends Error {
  readonly format: string;
  constructor(format: string) {
    super(`a ${format} file that names siblings is read as a store`);
    this.format = format;
  }
}

/** The core's chooser that chose a file's profile (`irChoose` in ../index.ts), which the run of
 * that profile takes (`zarrifyIr`'s `chosen`): what it read is served to the parser with no
 * request, and counts once in the summary's `planner` counts, as in the Python and CLI hosts (its
 * reads untimed: one may have come from a cache). `free` drops it, unless a run took it. */
export class ChosenFile {
  readonly format: IrFormat;
  #w: IrExports;
  #c: number | undefined;
  constructor(w: IrExports, format: IrFormat, c: number) {
    this.#w = w;
    this.format = format;
    this.#c = c;
  }
  /** The chooser, for the run that takes it (`vz_run_chosen` consumes it). */
  take(): number {
    const c = this.#c;
    if (c === undefined) throw new Error("the chooser was taken");
    this.#c = undefined;
    return c;
  }
  /** Drops the chooser, unless a run took it. */
  free(): void {
    if (this.#c !== undefined) this.#w.vz_choose_free(this.#c);
    this.#c = undefined;
  }
}

/** Zarrifies `source` (the file at `url`) as `format`, whose parser rejects a file that is not
 * its profile's, the run taking `options.chosen`, the chooser that chose `format`; the output's
 * format is the run's (an HDF5 file the core finds to be IMS is "ims"). A file the core refuses
 * is an ImageError; a source that cannot be read, its own error. */
export async function zarrifyIr(
  format: IrFormat,
  url: string,
  source: RangeSource,
  options: { checksums?: boolean; signal?: AbortSignal; chosen?: ChosenFile } = {},
): Promise<IrOutput> {
  const w = await ir();
  const f = utf8.encode(format);
  const chosen = options.chosen;
  if (chosen !== undefined && chosen.format !== format) throw new Error(`a run of ${format} given the chooser of ${chosen.format}`);
  const made = chosen !== undefined
    ? Number(w.vz_run_chosen(chosen.take(), source.remote ? 1 : 0, source.concurrency))
    : Number(w.vz_run_new(put(w, f), f.length, BigInt(source.size), source.remote ? 1 : 0, source.concurrency));
  if (made < 0) throw rejection(w, made);
  const p = made;
  let live = true;
  try {
    if (!source.multirange) w.vz_run_multirange(p, 0);
    const settings = source.planner;
    if (settings) w.vz_run_settings(p, settings.byteCost ?? -1, BigInt(settings.wholeBelow ?? 1 << 20));
    const head = source.head;
    if (head !== undefined && head.data.length > 0) {
      w.vz_run_seed(p, BigInt(head.offset), put(w, head.data), head.data.length);
      w.vz_run_observe(p, BigInt(head.data.length), head.seconds);
    }
    for (;;) {
      options.signal?.throwIfAborted();
      const r = Number(w.vz_run_poll(p));
      if (r < 0) throw rejection(w, r);
      if (r === 0) break;
      await perform(w, p, source, decodeRequests(out(w, r - 1)), options.signal);
    }
    if (w.vz_run_beside(p) !== 0) throw new NamesSiblings(format);
    live = false; // vz_run_output consumes the run
    const u = utf8.encode(url);
    // bit 0: the ranges will carry checksums, so a shard's are not joined
    const flags = options.checksums ? 1 : 0;
    const n = Number(w.vz_run_output(p, put(w, u), u.length, flags));
    if (n < 0) throw rejection(w, n);
    const o = decodeOutput(out(w, n));
    return { format: (o.summary.format as IrFormat | undefined) ?? format, ...o };
  } finally {
    if (live) w.vz_run_free(p);
  }
}

/** The requests of a poll: each one's spans [start, end). */
export function decodeRequests(b: Uint8Array): Span[][] {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 0;
  const u32 = () => ((at += 4), v.getUint32(at - 4, true));
  const u64 = () => ((at += 8), Number(v.getBigUint64(at - 8, true)));
  const reqs: Span[][] = [];
  for (let k = u32(); k > 0; k--) {
    const spans: Span[] = [];
    for (let n = u32(); n > 0; n--) spans.push([u64(), u64()]);
    reqs.push(spans);
  }
  return reqs;
}

/** Performs a poll's requests, at most `source.concurrency` at a time, completing each
 * as it arrives. Every request has settled when this returns or throws (the run is
 * not touched after a failure). */
async function perform(w: IrExports, p: number, source: RangeSource, reqs: Span[][], signal?: AbortSignal): Promise<void> {
  const abort = new AbortController();
  const onAbort = () => abort.abort(signal?.reason);
  signal?.addEventListener("abort", onAbort, { once: true });
  let next = 0;
  let failure: { error: unknown } | undefined;
  const worker = async () => {
    while (failure === undefined && next < reqs.length) {
      const k = next++;
      try {
        const t = performance.now();
        const parts = await source.fetch(reqs[k], abort.signal);
        const seconds = (performance.now() - t) / 1000;
        if (failure !== undefined) return;
        let r: number;
        if (parts === null) {
          r = Number(w.vz_run_complete(p, k, 0, 0, 0, seconds));
        } else {
          const n = parts.reduce((s, x) => s + x.length, 0);
          const ptr = w.vz_alloc(n) >>> 0;
          const mem = new Uint8Array(w.memory.buffer, ptr, n);
          let at = 0;
          for (const x of parts) {
            mem.set(x, at);
            at += x.length;
          }
          r = Number(w.vz_run_complete(p, k, 1, ptr, n, seconds));
        }
        if (r < 0) throw rejection(w, r);
      } catch (e) {
        failure ??= { error: e };
        abort.abort();
      }
    }
  };
  const workers = Array.from({ length: Math.max(1, Math.min(source.concurrency, reqs.length)) }, worker);
  await Promise.allSettled(workers);
  signal?.removeEventListener("abort", onAbort);
  if (failure !== undefined) throw failure.error;
}

/** A part of a reference of the core's output: of source 0 (kind 0), of a data source
 * (1, numbered from 1), literal bytes (2), or of a store's object (3, by its key). */
export type RawPart =
  | { kind: 0; offset: bigint; length: bigint }
  | { kind: 1; source: number; offset: bigint; length: bigint }
  | { kind: 2; data: Uint8Array }
  | { kind: 3; key: string; offset: bigint; length: bigint };

/** A run's output (`Out::encode`) as it is: the url, the summary, the lazy prefixes, the
 * data sources, the entries and the references. */
export interface RawOutput {
  url: string;
  summary: Record<string, unknown>;
  lazy: string[];
  data: Uint8Array[];
  entries: [string, Uint8Array][];
  refs: [string, RawPart[]][];
}

export function decodeRaw(b: Uint8Array): RawOutput {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 0;
  const u8 = () => v.getUint8(at++);
  const u32 = () => ((at += 4), v.getUint32(at - 4, true));
  const u64 = () => ((at += 8), v.getBigUint64(at - 8, true));
  const bytes = () => {
    const n = u32();
    at += n;
    return b.slice(at - n, at);
  };
  const str = () => text(bytes());
  if (text(b.subarray(0, 4)) !== "VZO1") throw new Error("not an output of the IR core");
  at = 4;
  const url = str();
  const summary = JSON.parse(str()) as Record<string, unknown>;
  const lazy: string[] = [];
  for (let n = u32(); n > 0; n--) lazy.push(str());
  const data: Uint8Array[] = [];
  for (let n = u32(); n > 0; n--) data.push(bytes());
  const entries: [string, Uint8Array][] = [];
  for (let n = u32(); n > 0; n--) entries.push([str(), bytes()]);
  const refs: [string, RawPart[]][] = [];
  for (let n = u32(); n > 0; n--) {
    const key = str();
    const parts: RawPart[] = [];
    for (let m = u32(); m > 0; m--) {
      const tag = u8();
      if (tag === 0) parts.push({ kind: 0, offset: u64(), length: u64() });
      else if (tag === 1) parts.push({ kind: 1, source: u32(), offset: u64(), length: u64() });
      else if (tag === 2) parts.push({ kind: 2, data: bytes() });
      else if (tag === 3) parts.push({ kind: 3, key: str(), offset: u64(), length: u64() });
      else throw new Error(`unknown part kind ${tag} in the IR core's output`);
    }
    refs.push([key, parts]);
  }
  if (at !== b.length) throw new Error("trailing bytes in the IR core's output");
  return { url, summary, lazy, data, entries, refs };
}

/** An output's bytes entries: the hierarchy's documents (the late ones, the core's rule
 * `refkv_core::host::late`) stored, and the source metadata node's documents (and those under the
 * other lazy prefixes) and copied bytes compressed, as every host writes them. */
export function bytesEntries(entries: [string, Uint8Array][], lazy: string[]): EntryDesc[] {
  const late = rule<boolean[]>("late", { keys: entries.map(([k]) => k), lazy });
  return entries.map(([key, bytes], i) => (late[i] ? { key, bytes } : { key, bytes, compress: true }));
}

/** A run's output (`Out::encode`) as the writer's archive description: source 0 the
 * file, then the data sources; the hierarchy's documents stored, and the source
 * metadata node's documents (and those under the other lazy prefixes) and copied
 * bytes compressed, as the Python host writes them. */
export function decodeOutput(b: Uint8Array): ArchiveDesc & { summary: Record<string, unknown> } {
  const raw = decodeRaw(b);
  const sources: Source[] = [{ url: raw.url }, ...raw.data.map((data) => ({ data }))];
  const entries: EntryDesc[] = bytesEntries(raw.entries, raw.lazy);
  for (const [key, parts] of raw.refs) {
    const ranges: Range[] = parts.map((p) => {
      if (p.kind === 0) return { source: 0, offset: p.offset, length: p.length };
      if (p.kind === 1) return { source: p.source, offset: p.offset, length: p.length };
      if (p.kind === 2) return { data: p.data };
      throw new Error("a reference to a store's object in a file's output");
    });
    entries.push({ key, ranges });
  }
  return { sources, entries, summary: raw.summary };
}
