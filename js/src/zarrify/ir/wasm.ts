// The Rust core (rust/refkv-core) as a WebAssembly instance: compiled and
// instantiated once, lazily, and shared by every run. Runs are pointers into its
// memory, so several can be in progress at once; JavaScript calls into it one at
// a time, and each call's result (at `vz_out()`) is read before the next call.
// Memory can grow during any call, so views of it are made after each call.

import { compileIr } from "#irwasm";

/** The C-ABI of rust/refkv-core/src/wasm.rs that the runs, and the `refkv.fits_tiles` and
 * `refkv.grib` codecs, use. */
export interface IrExports {
  memory: WebAssembly.Memory;
  vz_alloc(n: number): number;
  vz_out(): number;
  vz_sniff(head: number, n: number): bigint;
  vz_choose_new(head: number, n: number, size: bigint): number;
  vz_choose_step(c: number): bigint;
  vz_choose_feed(c: number, offset: bigint, data: number, n: number, seconds: number): bigint;
  vz_choose_free(c: number): void;
  vz_run_new(format: number, nf: number, size: bigint, remote: number, concurrency: number): bigint;
  vz_run_chosen(c: number, remote: number, concurrency: number): bigint;
  vz_run_seed(p: number, offset: bigint, data: number, n: number): void;
  vz_run_observe(p: number, n: bigint, seconds: number): void;
  vz_run_multirange(p: number, v: number): void;
  vz_run_settings(p: number, byteCost: number, wholeBelow: bigint): void;
  vz_run_poll(p: number): bigint;
  vz_run_beside(p: number): number;
  vz_run_complete(p: number, k: number, ok: number, data: number, n: number, seconds: number): bigint;
  vz_run_stats(p: number): bigint;
  vz_run_output(p: number, url: number, n: number, flags: number): bigint;
  vz_run_free(p: number): void;
  vz_store_new(format: number, nf: number, listing: number, nl: number, concurrency: number): bigint;
  vz_store_ignore(p: number, json: number, n: number): bigint;
  vz_store_scope(p: number, json: number, n: number): bigint;
  vz_store_profile(p: number): bigint;
  vz_store_poll(p: number): bigint;
  vz_store_probes(p: number): bigint;
  vz_store_found(p: number, size: bigint): bigint;
  vz_store_complete(p: number, k: number, data: number, n: number): bigint;
  vz_store_output(p: number, url: number, n: number, flags: number): bigint;
  vz_failed(): number;
  vz_store_free(p: number): void;
  vz_store_chosen(c: number, concurrency: number): bigint;
  vz_store_choose_new(listing: number, nl: number): bigint;
  vz_store_choose_step(c: number): bigint;
  vz_store_choose_format(c: number): bigint;
  vz_store_choose_feed(c: number, key: number, nk: number, data: number, n: number): bigint;
  vz_store_choose_free(c: number): void;
  vz_free(p: number, n: number): void;
  vz_fits_tiles_decode(chunk: number, n: number, config: number, nc: number, shape: number, rank: number): bigint;
  vz_grib_decode(chunk: number, n: number, config: number, nc: number, shape: number, rank: number): bigint;
  vz_call(name: number, nn: number, params: number, np: number): bigint;
}

let instance: Promise<IrExports> | undefined;
/** The instance, once `ir()` has instantiated it. */
let loaded: IrExports | undefined;

/** The shared instance (instantiated on first use; a failure is retried on the next). */
export function ir(): Promise<IrExports> {
  instance ??= (async () => {
    const module = await compileIr();
    const { exports } = await WebAssembly.instantiate(module, {});
    loaded = exports as unknown as IrExports;
    return loaded;
  })();
  instance.catch(() => (instance = undefined));
  return instance;
}

/** A host rule of the core refused its parameters (`vz_call`): `kind` is `rejected` (the input
 * is rejected), `no_codec` or `bad` (parameters or an argument the rule does not take). */
export class RuleError extends Error {
  readonly kind: string;
  constructor(kind: string, message: string) {
    super(message);
    this.kind = kind;
  }
}

const utf8 = new TextEncoder();

/**
 * The core's host rule (or coding routine) `name` of `params`, its JSON result
 * (rust/refkv-core/src/host, `vz_call`): synchronous, so the instance must be instantiated
 * already (`await ir()` first); a RuleError when the rule refuses.
 */
export function rule<T = unknown>(name: string, params: Record<string, unknown> = {}): T {
  const w = loaded;
  if (w === undefined) throw new Error(`the IR core is not instantiated: await ir() before the rule ${name}`);
  const n = utf8.encode(name);
  const p = utf8.encode(JSON.stringify(params));
  const r = Number(w.vz_call(put(w, n), n.length, put(w, p), p.length));
  const text = new TextDecoder().decode(out(w, Math.abs(r)));
  if (r < 0) {
    const e = JSON.parse(text) as { kind: string; message: string };
    throw new RuleError(e.kind, e.message);
  }
  return JSON.parse(text) as T;
}

/** A response's bytes as a rule takes them: one character U+0000 to U+00FF per byte. */
export function latin1(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return s;
}

/** Copies `bytes` into memory the core allocates (and takes ownership of): its pointer. */
export function put(w: IrExports, bytes: Uint8Array): number {
  const p = w.vz_alloc(bytes.length) >>> 0;
  new Uint8Array(w.memory.buffer, p, bytes.length).set(bytes);
  return p;
}

/** A copy of the `n` bytes of the last call's result. */
export function out(w: IrExports, n: number): Uint8Array {
  return new Uint8Array(w.memory.buffer, w.vz_out() >>> 0, n).slice();
}
