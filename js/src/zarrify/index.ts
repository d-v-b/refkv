// Zarrifying an image file by the profile the core's chooser gives by its bytes
// (spec/zarrify.md §1.2 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>),
// or a store by the profile the core's store chooser gives by its root keys and documents (§1.4
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>); the formats are
// those of docs/zarrify/README.md (the registry, formats/<name>/profile.json). Every one is
// zarrified by the Rust core (ir/, rust/refkv-core), whose runs may still decide between a
// container and a refinement with no detector; store.ts holds the store machinery.

import { blockReader, type ByteReader, ImageError } from "./common.ts";
import { ChosenFile, type IrFormat, NamesSiblings, rejection, zarrifyIr } from "./ir/run.ts";
import { ir, out, put, rule, RuleError } from "./ir/wasm.ts";
import { type RangeSource, readerSource } from "./ir/source.ts";
import { irStoreChoose, type StoreProfile, zarrifyStoreIr } from "./ir/store.ts";
import { BESIDE, type BesideFormat, ON_DEMAND, scopeKeys, zarrifyVsi } from "./ir/vsi.ts";
import { chooseProfile, closeStore, objectUrls, openHttpStore, type Store } from "./store.ts";
import { REGISTRY } from "./profiles.ts";
import type { Policy } from "../archive.ts";
import { crc32c } from "../deflate.ts";
import type { ArchiveDesc } from "../writer.ts";

/**
 * How a zarrifier pins its sources and checksums its ranges (spec/zarrify.md §1.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>, §1.4
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>).
 */
export interface PinOptions {
  /** The input file's strong ETag, if every response gave the same one (an `etag` pin). */
  etag?: () => string | undefined;
  /**
   * Record the CRC-32C of every range of a url source (spec/refkv.md §4.2
   * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>), reading its bytes.
   */
  checksums?: boolean;
  /** For a VSI or NRRD input: opens the file `key` beside the named file (`key` relative to its
   * directory), or undefined when it does not exist (ir/vsi.ts); by default the files are read
   * at the input URL's directory over http(s), with the named file's options. */
  open?: (key: string) => Promise<RangeSource | undefined>;
  /** What a file input may read besides itself, when it names files beside it (spec/zarrify.md
   * §1.9 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>):
   * URLs, each the input URL's directory (the default) or a file or directory below it. `open` is
   * not called for a file outside it, and an input that needs one is rejected, naming it; `[url]`
   * reads the input alone. For an untrusted file beside files it must not reach. A RangeError for
   * an entry outside the input's directory. */
  scope?: readonly string[];
}

/** The most bytes `addChecksums` reads at once: a longer range (the reference to a whole file,
 * `refkv_source/file`) is read and checked in pieces of this size, never held whole. */
export const CHECKSUM_BLOCK = 1 << 24;

/**
 * Records on every range of a url source the CRC-32C of its bytes (spec/refkv.md
 * §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>), read by `read(url,
 * offset, length)` in pieces of at most `block` bytes.
 */
export async function addChecksums(
  desc: ArchiveDesc,
  read: (url: string, offset: number, length: number) => Promise<Uint8Array>,
  block: number = CHECKSUM_BLOCK,
): Promise<void> {
  for (const e of desc.entries) {
    if (!("ranges" in e)) continue;
    for (const r of e.ranges) {
      if ("data" in r || r.crc32c !== undefined) continue;
      const url = desc.sources[r.source].url;
      if (url === undefined) continue;
      let crc = 0;
      for (let at = 0; at < Number(r.length); at += block) {
        const n = Math.min(block, Number(r.length) - at);
        crc = crc32c(await read(url, Number(r.offset) + at, n), crc);
      }
      r.crc32c = crc;
    }
  }
}

const NOT_SUPPORTED = "not a file of any supported format";

type ImageDesc = ArchiveDesc & { format: IrFormat; summary: object };

/** `exact`, when given, reads exactly the ranges asked for, past `read`'s block cache: the
 * Rust core's requests, which it plans itself, are read with it.
 * Source 0 pins the file's size, and its ETag when `pins.etag` gives one (§1.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>); with
 * `pins.checksums`, the ranges of source 0 carry the CRC-32C of their bytes. */
export async function zarrifyImage(
  url: string,
  read: ByteReader,
  fileSize: number,
  exact?: ByteReader,
  pins: PinOptions = {},
): Promise<ImageDesc> {
  return zarrifyWith(url, { read, size: fileSize, exact, source: readerSource(exact ?? read, fileSize) }, pins);
}

/** Zarrifies the file a range source reads, such as an http(s) object opened under the
 * reader policy by `openHttpSource` (ir/source.ts): the Rust core plans its requests
 * (several at once, multi-range ones where the server answers them), and the other
 * profiles read it through a block cache. Source 0 pins the size, and the ETag when
 * every response gave the same strong one (`pins.etag`, else the source's). */
export async function zarrifySource(url: string, source: RangeSource, pins: PinOptions = {}): Promise<ImageDesc> {
  const exact: ByteReader = (o, n) => source.read(o, n);
  const read = blockReader(exact, source.size);
  const etag = pins.etag ?? (source.etag ? () => source.etag!() : undefined);
  return zarrifyWith(url, { read, size: source.size, exact, source }, { ...pins, ...(etag ? { etag } : {}) });
}

interface Input {
  read: ByteReader;
  size: number;
  exact?: ByteReader;
  source: RangeSource;
}

async function zarrifyWith(url: string, input: Input, pins: PinOptions): Promise<ImageDesc> {
  await ir(); // the scope rule is the core's
  // the scope's keys, before anything is read
  const within = pins.scope === undefined ? undefined : scopeKeys(url, pins.scope);
  // a VSI file is read with its tile files, and a NRRD header with its data file, as a store
  // (ir/vsi.ts): its sources are the files some reference uses, their sizes pinned, not source 0
  // alone
  const choice = await irChoose(input.read, input.size, input.source.head);
  if (choice === undefined) throw new ImageError(NOT_SUPPORTED);
  try {
    return await zarrifyChosen(url, input, pins, within, choice);
  } finally {
    choice.free(); // unless its run took it
  }
}

async function zarrifyChosen(
  url: string,
  input: Input,
  pins: PinOptions,
  within: string[] | undefined,
  choice: ChosenFile,
): Promise<ImageDesc> {
  const format = choice.format;
  const asStore = async (beside: BesideFormat): Promise<ImageDesc> => {
    const options = {
      ...(pins.open ? { open: pins.open } : {}),
      ...(within !== undefined ? { scope: within } : {}),
      checksums: pins.checksums === true,
    };
    const { store, ...desc } = await zarrifyVsi(url, input.source, options, beside);
    if (pins.checksums) {
      const names = [...store.objects.keys()];
      const urls = objectUrls(store.url, names);
      const keys = new Map(names.map((k, i) => [urls[i], k]));
      await addChecksums(desc, (u, o, n) => store.readRange!(keys.get(u)!, o, n));
    }
    return { format: beside, ...desc };
  };
  if (format in BESIDE && !ON_DEMAND.has(format)) return asStore(format as BesideFormat);
  let desc;
  try {
    desc = await zarrifyIr(format, url, input.source, { checksums: pins.checksums === true, chosen: choice });
  } catch (e) {
    if (e instanceof NamesSiblings && e.format in BESIDE) return asStore(e.format as BesideFormat);
    throw e;
  }
  const etag = pins.etag?.();
  desc.sources[0] = { ...desc.sources[0], size: BigInt(input.size), ...(etag !== undefined ? { etag } : {}) };
  if (pins.checksums) await addChecksums(desc, (_u, o, n) => (input.exact ?? input.read)(o, n));
  return desc;
}

/**
 * The format of the Rust core a file's first bytes select, if one: its `Format::sniff` (§1.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), which tests each file
 * profile's signature in the registry's `sniff` order, and none of the detectors that read more
 * (an NDPI is a TIFF here; `irChoose` gives NDPI).
 */
export async function irFormat(head: Uint8Array): Promise<IrFormat | undefined> {
  const w = await ir();
  const n = Number(w.vz_sniff(put(w, head), head.length));
  return n > 0 ? new TextDecoder().decode(out(w, n)) : undefined;
}

/**
 * The profile of a file, chosen apart from parsing it by the Rust core's chooser (§1.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>), from the first bytes the
 * source holds already (`held`, when its offset is 0) and what the chooser reads: the rest of the
 * file's first 552 bytes, of its first 65,600 when no detector claims the file, and what the
 * profiles' detectors read: the chooser, which the profile's run takes (`zarrifyIr`'s `chosen`)
 * and the caller frees if none does. Undefined when no profile's detector claims the file.
 */
export async function irChoose(
  read: ByteReader,
  size: number,
  held?: { offset: number; data: Uint8Array },
): Promise<ChosenFile | undefined> {
  const w = await ir();
  const head = held !== undefined && held.offset === 0 ? held.data : new Uint8Array(0);
  const c = w.vz_choose_new(put(w, head), head.length, BigInt(size));
  let chosen = false;
  try {
    for (;;) {
      const r = Number(w.vz_choose_step(c));
      if (r < 0) throw rejection(w, r);
      const step = JSON.parse(new TextDecoder().decode(out(w, r))) as { read?: [number, number][]; chosen?: IrFormat };
      if (step.read === undefined) {
        if (step.chosen === undefined) return undefined;
        chosen = true;
        return new ChosenFile(w, step.chosen, c);
      }
      for (const [offset, n] of step.read) {
        const data = await read(offset, n);
        // untimed (NaN): a read may have come from a cache
        const f = Number(w.vz_choose_feed(c, BigInt(offset), put(w, data), data.length, NaN));
        if (f < 0) throw rejection(w, f);
      }
    }
  } finally {
    if (!chosen) w.vz_choose_free(c);
  }
}

/**
 * Is `url` a store input (§1.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>): a URL whose path ends in
 * `/`? The core's rule (`refkv_core::host::input`); the instance must be instantiated (`ir()`).
 */
export function isStoreUrl(url: string): boolean {
  try {
    return rule<{ kind: string }>("input", { location: url }).kind === "store";
  } catch (e) {
    if (e instanceof RuleError) return false; // a `file:` URL that names no path: refused later, as a file
    throw e;
  }
}

/** Zarrifies a store by the profile the core's store chooser chooses (§1.4 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): a listed one, or the
 * one at an http(s) URL, listed and read by `openHttpStore` under the reader policy
 * `options.policy` (spec/refkv.md §6.7
 * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>; default: private and
 * special hosts refused). Every
 * source pins its object's size; with `options.checksums`, every range carries the
 * CRC-32C of its bytes. */
export async function zarrifyStore(
  input: Store | string,
  options: PinOptions & { policy?: Policy; headers?: Record<string, string> } = {},
): Promise<ArchiveDesc & { format: StoreProfile; summary: object }> {
  if (typeof input !== "string" && (options.policy !== undefined || options.headers !== undefined)) {
    // a listed store was opened under its policy already
    throw new TypeError("zarrifyStore: a policy applies to a store URL; pass it to openHttpStore for an opened store");
  }
  const store = typeof input === "string"
    ? await openHttpStore(input, { policy: options.policy ?? {}, headers: options.headers ?? {} })
    : input;
  const pins = options;
  const desc = await zarrifyStoreProfile(store, pins.checksums === true);
  if (pins.checksums) {
    const names = [...store.objects.keys()];
    const urls = objectUrls(store.url, names);
    const keys = new Map(names.map((k, i) => [urls[i], k]));
    await addChecksums(desc, async (u, o, n) => {
      const key = keys.get(u)!;
      return store.readRange ? store.readRange(key, o, n) : (await store.read(key)).subarray(o, o + n);
    });
  }
  return desc;
}

async function zarrifyStoreProfile(
  store: Store,
  checksums = false,
): Promise<ArchiveDesc & { format: StoreProfile; summary: object }> {
  const options = { checksums };
  try {
    // the choice is a rule of the core, which a store built by its caller has not instantiated
    await ir();
    // the profile the core's store chooser chooses (a Zarr v2 store is OME-Zarr 0.4's or not),
    // apart from parsing it, then the run of the store format that runs it, named that profile;
    // the core's rule rejects a store no store format's keys choose
    const choice = await irStoreChoose(store);
    try {
      const chosen = choice?.profile ?? chooseProfile(store);
      const format = REGISTRY.find((e) => e.name === chosen)?.chosen_by ?? chosen;
      const { profile, ...desc } = await zarrifyStoreIr(format, store, { ...options, chosen: choice });
      return { format: profile, ...desc };
    } finally {
      choice?.free(); // unless its run took it
    }
  } finally {
    closeStore(store);
  }
}
