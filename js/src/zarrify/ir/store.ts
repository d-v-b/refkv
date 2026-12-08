// Zarrifying a store with the Rust core's store runs (rust/refkv-core/src/run/store.rs, their
// formats in rust/refkv-core/src/formats/mod.rs;
// spec/zarrify.md §1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>):
// the core parses the listing and the objects it reads, and projects the convention's hierarchy
// with the references to the store's objects; this host lists the store (store.ts), gives the core the keys the
// listing ignores, performs its batches of object reads (each a request for at most 16 spans of one
// object, at most the store's concurrency at a time), and turns its output (`Out::encode`) into the
// writer's archive description: one url source per object some reference uses, its listed
// size pinned, in order of first use, then the data sources (spec/zarrify.md §1.4
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>). The twin of
// `parse_store_async` in python/src/refkv/host/runs.py and `Output` in python/src/refkv/ir/output.py.

import type { Range, Source } from "../../protobuf.ts";
import type { ArchiveDesc, EntryDesc } from "../../writer.ts";
import { type Profile, REGISTRY } from "../profiles.ts";
import { compareKeys, objectUrls, type Store, StoreError } from "../store.ts";
import { bytesEntries, decodeRaw, type RawOutput } from "./run.ts";
import { ir, type IrExports, out, put } from "./wasm.ts";

/** A store format of the core: a profile with a `store_run` in the registry (formats/<name>/profile.json). */
export type StoreFormat = Profile;
/** The profiles a store format's run may be named (its rejections name them): its own, or a
 * refinement of it, OME-Zarr's for a Zarr v2 store whose root declares OME-NGFF 0.4. */
export type StoreProfile = Profile;

const utf8 = new TextEncoder();
const text = (b: Uint8Array) => new TextDecoder().decode(b);

/** The store run's error: a StoreError naming `format` (none before a format is chosen) for a
 * rejection of the store, or a plain Error for a failure of refkv's (`vz_failed`), which is no
 * rejection. */
function rejection(w: IrExports, r: number, format?: StoreProfile): Error {
  return w.vz_failed() !== 0 ? new Error(text(out(w, -r))) : new StoreError(text(out(w, -r)), format);
}

/** The core's store chooser that chose a store's profile (`irStoreChoose`), which the store run
 * of that profile takes (`zarrifyStoreIr`'s `chosen`): the run is over its listing, reads the
 * store as the profile chosen (its store format's own, or a refinement of it), and is served the
 * documents it read with no request, counting them once. `free` drops it, unless a run took it. */
export class ChosenStore {
  readonly profile: StoreProfile;
  #w: IrExports;
  #c: number | undefined;
  constructor(w: IrExports, profile: StoreProfile, c: number) {
    this.#w = w;
    this.profile = profile;
    this.#c = c;
  }
  /** The chooser, for the run that takes it (`vz_store_chosen` consumes it). */
  take(): number {
    const c = this.#c;
    if (c === undefined) throw new Error("the store chooser was taken");
    this.#c = undefined;
    return c;
  }
  /** Drops the chooser, unless a run took it. */
  free(): void {
    if (this.#c !== undefined) this.#w.vz_store_choose_free(this.#c);
    this.#c = undefined;
  }
}

/**
 * The profile of the listed `store`, chosen apart from parsing it by the core's store chooser
 * (rust/refkv-core/src/run/choose.rs, `StoreChooser`; spec/zarrify.md §1.4
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): the store format
 * its root keys choose, then that format's own profile or a refinement's whose detector claims the
 * store (a Zarr v2 store is OME-Zarr's or not): the chooser, which the profile's run takes
 * (`zarrifyStoreIr`'s `chosen`) and the caller frees if none does. Undefined when no store
 * format's keys choose the store. A store it refuses is a StoreError naming the store format the
 * root keys chose. The twin of `chosen_store` in python/src/refkv/host/runs.py.
 */
export async function irStoreChoose(store: Store): Promise<ChosenStore | undefined> {
  const w = await ir();
  const listing = [...store.objects].sort((a, b) => compareKeys(a[0], b[0]));
  const l = utf8.encode(JSON.stringify(listing));
  const made = Number(w.vz_store_choose_new(put(w, l), l.length));
  if (made < 0) throw rejection(w, made);
  const c = made;
  let chosen = false;
  try {
    // the store format the root keys chose, which a refusal names (read before a step overwrites
    // the output)
    const n = Number(w.vz_store_choose_format(c));
    const format = n > 0 ? (text(out(w, n)) as StoreFormat) : undefined;
    for (;;) {
      const r = Number(w.vz_store_choose_step(c));
      if (r < 0) throw rejection(w, r, format);
      const step = JSON.parse(text(out(w, r))) as { read?: string[]; chosen?: StoreProfile };
      if (step.read === undefined) {
        if (step.chosen === undefined) return undefined;
        chosen = true;
        return new ChosenStore(w, step.chosen, c);
      }
      for (const key of step.read) {
        const data = await store.read(key);
        const k = utf8.encode(key);
        const f = Number(w.vz_store_choose_feed(c, put(w, k), k.length, put(w, data), data.length));
        if (f < 0) throw rejection(w, f, format);
      }
    }
  } finally {
    if (!chosen) w.vz_store_choose_free(c);
  }
}

/** Zarrifies the listed `store` with the core's store format `format`: the keys its listing
 * ignores given to the run (the recorded ignored keys, which the projection records, and the
 * empty `d/` keys, a SAFE directory's directories), its objects read at most
 * `options.concurrency` (default `store.concurrency`) at a time. A store the core refuses is a
 * StoreError naming the profile the store is read as: the one `options.chosen` chose, else
 * `format` (for one of the output's checks, the run's profile); an object that cannot be read,
 * its own error. The result's `profile` is the run's profile: the format's own, or the refinement of
 * it that `options.chosen` chose.
 * @param options.chosen the store chooser that chose the store's profile, of `format`'s family,
 * which the run takes (`StoreRun::chosen`): the run is over its listing, reads the store as the
 * profile chosen, rejecting one a refinement's test does not claim, and is served the documents
 * the chooser read.
 * @param options.scope the keys of the input's scope (spec/zarrify.md §1.9
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>, Scope;
 * `scopeKeys` in vsi.ts): the run asks `store` to probe no key outside it. */
export async function zarrifyStoreIr(
  format: StoreFormat,
  store: Store,
  options: {
    concurrency?: number;
    checksums?: boolean;
    scope?: string[];
    chosen?: ChosenStore;
  } = {},
): Promise<ArchiveDesc & { profile: StoreProfile; summary: Record<string, unknown> }> {
  const w = await ir();
  // the profile the store is read as (chosen, or named), which a rejection names
  const profile: StoreProfile = options.chosen?.profile ?? format;
  if (options.chosen !== undefined && (REGISTRY.find((e) => e.name === profile)?.chosen_by ?? profile) !== format) {
    throw new Error(`a store run of ${format} given the chooser of ${profile}`);
  }
  // documents read ahead (choosing the profile does): the run takes those read, and reads the
  // rest itself, so that at most `concurrency` reads are in flight
  await store.prefetch?.drain();
  const listing = [...store.objects].sort((a, b) => compareKeys(a[0], b[0]));
  const f = utf8.encode(format);
  const l = utf8.encode(JSON.stringify(listing));
  const concurrency = Math.max(1, options.concurrency ?? store.concurrency ?? 1);
  const made = options.chosen !== undefined
    ? Number(w.vz_store_chosen(options.chosen.take(), concurrency))
    : Number(w.vz_store_new(put(w, f), f.length, put(w, l), l.length, concurrency));
  if (made < 0) throw rejection(w, made, profile);
  const p = made;
  let live = true;
  try {
    const ig = utf8.encode(JSON.stringify([store.ignored ?? [], store.folders ?? []]));
    const g = Number(w.vz_store_ignore(p, put(w, ig), ig.length));
    if (g < 0) throw rejection(w, g, profile);
    if (options.scope !== undefined) {
      const sc = utf8.encode(JSON.stringify(options.scope));
      const s = Number(w.vz_store_scope(p, put(w, sc), sc.length));
      if (s < 0) throw rejection(w, s, profile);
    }
    for (;;) {
      const n = Number(w.vz_store_poll(p));
      if (n < 0) throw rejection(w, n, profile);
      if (n === 0) break;
      const reqs = decodeRequests(out(w, n - 1));
      if (reqs.length === 0) {
        // a batch of probes (a VSI input's tile files, formats/vsi/spec.md §9.2
        // <https://github.com/d-v-b/refkv/blob/main/formats/vsi/spec.md#92-the-tile-files>, a
        // detached NRRD header's data file): each
        // key answered with its size, or -1 when it does not exist; a found one joins the listing
        const keys = JSON.parse(text(out(w, Number(w.vz_store_probes(p))))) as string[];
        for (const key of keys) {
          const size = store.probe ? await store.probe(key) : store.objects.get(key);
          const r = Number(w.vz_store_found(p, BigInt(size ?? -1)));
          if (r < 0) throw rejection(w, r, profile);
          if (size !== undefined) {
            listing.push([key, size]);
            store.objects.set(key, size);
          }
        }
        continue;
      }
      await perform(w, p, store, listing, reqs, concurrency, profile);
    }
    // the output's checks are the run's profile's (OME-Zarr's for a Zarr v2 store given that
    // refinement), which its rejection names
    const decided: StoreProfile = text(out(w, Number(w.vz_store_profile(p))));
    live = false; // vz_store_output consumes the run
    const u = utf8.encode(store.url);
    // bit 0: the ranges will carry checksums, which the core's seal measures
    const flags = options.checksums ? 1 : 0;
    const n = Number(w.vz_store_output(p, put(w, u), u.length, flags));
    if (n < 0) throw rejection(w, n, decided);
    const raw = decodeRaw(out(w, n));
    return {
      ...storeDesc(raw, new Map(listing)),
      profile: decided,
      summary: { ...raw.summary, listingRequests: store.requests },
    };
  } finally {
    if (live) w.vz_store_free(p);
  }
}

/** The requests of a poll: each one's object (an index into the listing) and spans [start, end). */
function decodeRequests(b: Uint8Array): [number, [number, number][]][] {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 0;
  const u32 = () => ((at += 4), v.getUint32(at - 4, true));
  const u64 = () => ((at += 8), Number(v.getBigUint64(at - 8, true)));
  const reqs: [number, [number, number][]][] = [];
  for (let k = u32(); k > 0; k--) {
    const object = u32();
    const spans: [number, number][] = [];
    for (let n = u32(); n > 0; n--) spans.push([u64(), u64()]);
    reqs.push([object, spans]);
  }
  return reqs;
}

/** Performs a poll's requests, at most `concurrency` at a time; every request has settled
 * when this returns or throws. */
async function perform(w: IrExports, p: number, store: Store, listing: [string, number][],
                       reqs: [number, [number, number][]][], concurrency: number, profile: StoreProfile): Promise<void> {
  let next = 0;
  let failure: { error: unknown } | undefined;
  const worker = async () => {
    while (failure === undefined && next < reqs.length) {
      const k = next++;
      try {
        const [object, spans] = reqs[k];
        const [key, size] = listing[object];
        const parts = spans.length === 1 && spans[0][0] === 0 && spans[0][1] === size
          ? [await whole(store, key)]
          : await Promise.all(spans.map(([a, b]) => readRange(store, key, a, b - a)));
        if (failure !== undefined) return;
        const n = parts.reduce((s, x) => s + x.length, 0);
        const ptr = w.vz_alloc(n) >>> 0;
        const mem = new Uint8Array(w.memory.buffer, ptr, n);
        let at = 0;
        for (const x of parts) {
          mem.set(x, at);
          at += x.length;
        }
        const r = Number(w.vz_store_complete(p, k, ptr, n));
        if (r < 0) throw rejection(w, r, profile);
      } catch (e) {
        failure ??= { error: e };
      }
    }
  };
  await Promise.allSettled(Array.from({ length: Math.max(1, Math.min(concurrency, reqs.length)) }, worker));
  if (failure !== undefined) throw failure.error;
}

/** The whole object `key`, from what the store read already when it has it (a document kept,
 * or read ahead, as choosing the profile does), else read now: no document is read twice. */
async function whole(store: Store, key: string): Promise<Uint8Array> {
  const kept = store.kept?.get(key);
  store.kept?.delete(key);
  const r = kept ?? store.prefetch?.take(key);
  if (r === undefined) return store.read(key);
  const s = await r;
  if (!s.ok) throw s.error;
  return s.value;
}

async function readRange(store: Store, key: string, offset: number, length: number): Promise<Uint8Array> {
  if (length === 0) return new Uint8Array();
  if (store.readRange) return store.readRange(key, offset, length);
  return (await store.read(key)).subarray(offset, offset + length);
}

/** A store output as the writer's archive description: one url source per object some
 * reference uses, in order of first use (the references in order of their keys, each
 * one's ranges in order), its listed size pinned, then the data sources, also in order of
 * first use (spec/zarrify.md §1.4
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>; a Zarr v2
 * store's objects are each one reference's, so this is one source per reference, in order of
 * the entries' keys). */
export function storeDesc(raw: RawOutput, sizes: Map<string, number>): ArchiveDesc {
  const refs = [...raw.refs].sort((a, b) => compareKeys(a[0], b[0]));
  const objects = new Map<string, number>();
  for (const [, parts] of refs) {
    for (const x of parts) if (x.kind === 3 && !objects.has(x.key)) objects.set(x.key, objects.size);
  }
  const data = new Map<number, number>();
  const entries: EntryDesc[] = bytesEntries(raw.entries, raw.lazy);
  for (const [key, parts] of refs) {
    const ranges: Range[] = parts.map((x) => {
      if (x.kind === 3) return { source: objects.get(x.key)!, offset: x.offset, length: x.length };
      if (x.kind === 2) return { data: x.data };
      if (x.kind === 1) {
        if (!data.has(x.source)) data.set(x.source, objects.size + data.size);
        return { source: data.get(x.source)!, offset: x.offset, length: x.length };
      }
      throw new Error("a reference to source 0 in a store's output");
    });
    entries.push({ key, ranges });
  }
  const urls = objectUrls(raw.url, [...objects.keys()]);
  const sources: Source[] = [...objects.keys()].map((k, i) => {
    const size = sizes.get(k);
    return { url: urls[i], ...(size !== undefined ? { size: BigInt(size) } : {}) };
  });
  for (const i of data.keys()) sources.push({ data: raw.data[i - 1] });
  return { sources, entries };
}
