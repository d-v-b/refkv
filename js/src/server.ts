// Serves the values of vzip archives as plain HTTP, so that any Zarr reader
// can read them. Archives are either files and stores the handler zarrifies
// (every format of docs/zarrify/README.md) or existing .vzip files, named by URL:
//
//   <prefix>image/<id>/<key>     the file at decodeId(id), by its first bytes, or, if that
//                                URL ends in "/", the N5, Zarr v2 or OME-Zarr 0.4 store or the
//                                Sentinel-2 .SAFE directory there, zarrified by spec/zarrify.md
//   <prefix>tiff/<id>/<key>      the file at decodeId(id) as a TIFF, its first bytes untested
//   <prefix>archive/<id>/<key>   the .vzip archive at decodeId(id)
//   .../__vz__/archive.vzip      the archive itself (keys under __vz__/ are
//                                hidden, so no key can collide with it)
//
// `id` is the base64url encoding of the URL. Used by the service worker
// (sw.ts); kept free of service worker APIs so it can run under Node.

import { Archive, type Policy, type RangeFetcher, RefkvError } from "./archive.ts";
import { HttpResolutionError, noResponse, openHttpFile, readHttpRange } from "./http.ts";
import { ImageError } from "./zarrify/common.ts";
import { irChoose, isStoreUrl, zarrifySource, zarrifyStore } from "./zarrify/index.ts";
import { REGISTRY } from "./zarrify/profiles.ts";
import { zarrifyIr } from "./zarrify/ir/run.ts";
import { ir } from "./zarrify/ir/wasm.ts";
import { openHttpSource, type RangeSource, readerSource } from "./zarrify/ir/source.ts";
import { openHttpStore, StoreError, StoreLimitError, StoreReadError } from "./zarrify/store.ts";
import type { StoreProfile } from "./zarrify/ir/store.ts";
import { openArchive, writePhkv } from "./phkv.ts";
import { writeVzip } from "./writer.ts";

/** The title a rejection of the Rust core's store profiles carries, as the profiles' own errors did;
 * none for a SAFE directory, whose rejections read as a SAFE zip file's (an ImageError's, bare). */
function storeTitle(format: StoreProfile): string | undefined {
  return format === "safe" ? undefined : REGISTRY.find((e) => e.name === format)?.title;
}

export const ARCHIVE_KEY = "__vz__/archive.vzip";

/** The same for a handler that writes phkv stores (`format: "phkv"`): the store itself. */
export const PHKV_ARCHIVE_KEY = "__vz__/archive.phkv";

/** What a handler writes the archives it zarrifies as: a vzip archive, or a standalone phkv store. */
export type ArchiveFormat = "vzip" | "phkv";

/** Marks every response of the handler, so pages can tell it from the network's. */
export const WORKER_HEADER = "X-Vzip-Worker";

/** On a 502 for a request that got no response: why, where the browser could tell (a
 * `NoResponseCause`: `cors`, `unreachable` or `mixed-content`). */
export const ERROR_HEADER = "X-Vzip-Error";

/**
 * Marks a 503 answered while the archive is still being built (`pendingAfter`): the build goes
 * on, and the same request, made again, waits for it again.
 */
export const PENDING_HEADER = "X-Vzip-Pending";

const PENDING = Symbol("pending");

/** `p`'s value, or PENDING if it has not settled after `ms` (never, when `ms` is undefined). */
async function within<T>(p: Promise<T>, ms: number | undefined): Promise<T | typeof PENDING> {
  if (ms === undefined) return p;
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([p, new Promise<typeof PENDING>((r) => (timer = setTimeout(() => r(PENDING), ms)))]);
  } finally {
    clearTimeout(timer);
  }
}

export function encodeId(url: string): string {
  let s = "";
  for (const b of new TextEncoder().encode(url)) s += String.fromCharCode(b);
  return btoa(s).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

export function decodeId(id: string): string {
  if (!/^[A-Za-z0-9_-]+$/.test(id)) throw new Error(`invalid id ${id}`);
  const s = atob(id.replaceAll("-", "+").replaceAll("_", "/"));
  return new TextDecoder("utf-8", { fatal: true }).decode(
    Uint8Array.from(s, (c) => c.charCodeAt(0)),
  );
}

/**
 * Where the handler keeps the archives it zarrifies, so that they outlast it, by name
 * (`<kind>/<url>`, as `kind` and the URL appear in the route): the service worker's are in Cache
 * Storage (sw.ts). Its methods may fail: the handler then zarrifies as if nothing were saved.
 */
export interface SavedArchives {
  /** The archive's bytes (`writeVzip`'s output), if saved. */
  get(name: string): Promise<Uint8Array | undefined>;
  put(name: string, bytes: Uint8Array): Promise<void>;
  delete(name: string): Promise<void>;
}

export interface HandlerOptions {
  /** Absolute URL that every served path starts with, ending in "/". */
  prefix: string;
  /** Opens an image file for zarrifying; defaults to `openHttpSource` under `policy`. */
  openSource?: (url: string) => Promise<RangeSource>;
  /** Opens an image file as a reader, in place of `openSource` (its requests are not planned as remote ones). */
  openFile?: typeof openHttpFile;
  /**
   * Lists and reads store inputs (spec/zarrify.md §1.5
   * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>); defaults to
   * `storeFetch` under `policy`. A fetch given here is still checked by the policy on each URL
   * as written and on each response's final URL.
   */
  fetchStore?: (url: string, init?: RequestInit) => Promise<Response>;
  /**
   * Reads a range of a source of an archive the handler serves; defaults to `readHttpRange`.
   * The archive checks each URL against its policy before calling it, and passes the check for
   * redirect targets as `options.allow`.
   */
  fetchRange?: RangeFetcher;
  /**
   * The whole of the `.vzip` archive at a URL of the `archive/` route; defaults to a `fetch` that
   * throws an `HttpResolutionError` for no response or a status other than 2xx. The archive's
   * URL is not checked against `policy`: a fetch given here decides what it reads. The default
   * sends the browser's default credentials, since the application chose the URL; the archive's
   * sources are read without them unless `policy` has `allowSourceCredentials`.
   */
  fetchArchive?: (url: string) => Promise<Uint8Array>;
  /**
   * The reader policy (spec §6.7
   * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>) for `.vzip`
   * archives named by URL, and for
   * the image files and stores the handler zarrifies; the default allows http(s)
   * sources on public hosts. Archives
   * the handler zarrifies itself are read with the same policy, plus
   * `unverifiablePins`: their pins were taken from the responses the handler
   * has just read, and a cross-origin server may hide the headers that would
   * check them again.
   */
  policy?: Policy;
  /**
   * Milliseconds a request waits for an archive still being built before it is answered 503,
   * with PENDING_HEADER and `Retry-After: 0`; undefined (the default) waits until it is built.
   * A browser fails a request its service worker has not answered in 5 minutes, and zarrifying
   * a large input from a slow server can take longer, so the worker answers before then and the
   * page asks again (`fetchWorker` in client.ts).
   */
  pendingAfter?: number;
  /**
   * Where archives the handler zarrifies are saved, and looked up before zarrifying. A saved
   * archive is served as it is: its sources' pins (size, and ETag where the server showed one)
   * are checked as its values are read, and a read whose pin or range checksum fails (its
   * `RefkvError` has `sourceChanged`) answers 502 and drops the archive, here and from `saved`,
   * so the next request zarrifies the input again.
   */
  saved?: SavedArchives;
  /**
   * What the archives the handler zarrifies are written as (default `"vzip"`). An archive named
   * by URL (the `archive/` route) is opened as the format it is, whatever this says.
   */
  format?: ArchiveFormat;
}

/** `f()`'s value, or undefined if it throws or rejects. */
async function attempt<T>(f: () => Promise<T>): Promise<T | undefined> {
  try {
    return await f();
  } catch {
    return undefined;
  }
}

interface Opened {
  archive: Archive;
  filename: string;
}

function response(status: number, body: string | Uint8Array | null, headers: Record<string, string> = {}) {
  return new Response(body as BodyInit | null, {
    status,
    headers: {
      "Access-Control-Allow-Origin": "*",
      "Access-Control-Expose-Headers": `Content-Range, Content-Length, ${WORKER_HEADER}, ${ERROR_HEADER}, ${PENDING_HEADER}`,
      [WORKER_HEADER]: "1",
      ...(typeof body === "string" ? { "Content-Type": "text/plain; charset=utf-8" } : {}),
      ...headers,
    },
  });
}

/** Parses a single-range `Range` header; undefined means "serve it all". */
function parseRange(header: string | null, size: number): { start: number; end: number } | "unsatisfiable" | undefined {
  const m = header?.match(/^bytes=(\d*)-(\d*)$/);
  if (!m || (m[1] === "" && m[2] === "")) return undefined;
  if (m[1] === "") {
    const n = Number(m[2]);
    if (n === 0) return "unsatisfiable";
    return { start: Math.max(0, size - n), end: size };
  }
  const start = Number(m[1]);
  const end = m[2] === "" ? size : Math.min(size, Number(m[2]) + 1);
  if (start >= size || (m[2] !== "" && Number(m[2]) < start)) return "unsatisfiable";
  return { start, end };
}

/**
 * The request handler of the routes above, for the service worker (sw.ts) or a Node server: a
 * GET or HEAD request under `options.prefix` is answered with a value of the archive its route
 * names, opened or zarrified on its first request and kept for the next ones, honoring a single
 * `Range`. It never throws: a failure is a response, 404 for a key the archive lacks or a path
 * outside the routes, 416 for an unsatisfiable range, 422 for an input a profile rejects, 502 for
 * a source that cannot be read (with ERROR_HEADER when there was no response), 503 with
 * PENDING_HEADER for an archive still being built after `pendingAfter`, 507 for a store over a
 * limit, and 500 otherwise. Every response carries WORKER_HEADER and CORS headers.
 */
export function makeHandler(options: HandlerOptions): (request: Request) => Promise<Response> {
  const {
    prefix,
    fetchStore,
    fetchRange = (url, start, end, pins, options) => readHttpRange(url, start, end, pins, undefined, options),
    policy = {},
    pendingAfter,
    saved,
    format = "vzip",
    openSource = options.openFile
      ? async (url: string) => {
        const file = await options.openFile!(url);
        return readerSource(file.read, file.size, file.etag ? { etag: file.etag } : {});
      }
      : (url: string) => openHttpSource(url, { policy }),
    fetchArchive = async (url) => {
      const r = await fetch(url).catch(async (e: unknown) => {
        throw await noResponse(url, e);
      });
      if (!r.ok) throw new HttpResolutionError(`${url}: HTTP ${r.status}`);
      return new Uint8Array(await r.arrayBuffer());
    },
  } = options;
  const opened = new Map<string, Promise<Opened>>();

  // A build that fails stays here until a request reports its failure (one asking again after a
  // pending answer, say), which then forgets it, so the next request builds it again.
  function open(name: string, kind: string, url: string): Promise<Opened> {
    let p = opened.get(name);
    if (p === undefined) {
      p = (async () => {
        const base = url.split(/[?#]/, 1)[0];
        const trimmed = base.endsWith("/") ? base.slice(0, -1) : base;
        const stem = decodeURIComponent(trimmed.slice(trimmed.lastIndexOf("/") + 1)) || "archive";
        if (kind === "archive") {
          return { archive: await openArchive(await fetchArchive(url), url, fetchRange, policy), filename: stem };
        }
        const filename = `${stem.replace(/\.(ome\.tiff?|tiff?|nd2|n5|zarr)$/i, "")}.${format}`;
        const read = (bytes: Uint8Array) => openArchive(bytes, url, fetchRange, { ...policy, unverifiablePins: true });
        const kept = saved && await attempt(() => saved.get(name));
        if (kept !== undefined) {
          const archive = await attempt(() => read(kept));
          if (archive !== undefined) return { archive, filename };
          await attempt(() => saved!.delete(name));
        }
        let virtual;
        await ir(); // the host rules (`isStoreUrl`) are the core's
        if (kind === "image" && isStoreUrl(url)) {
          virtual = await zarrifyStore(await openHttpStore(url, { policy, ...(fetchStore ? { fetch: fetchStore } : {}) }));
        } else {
          const source = await openSource(url);
          if (kind === "tiff") {
            // a TIFF, or the profile of TIFF's family its detector chooses (NDPI, QPTIFF); any
            // other file is read as TIFF, which rejects it
            const choice = await irChoose((o, n) => source.read(o, n), source.size, source.head);
            try {
              const entry = REGISTRY.find((e) => e.name === choice?.format);
              const family = choice !== undefined && (choice.format === "tiff" || entry?.chosen_by === "tiff");
              virtual = family
                ? await zarrifyIr(choice.format, url, source, { chosen: choice })
                : await zarrifyIr("tiff", url, source);
            } finally {
              choice?.free(); // unless its run took it
            }
            const etag = source.etag?.();
            // spec/zarrify.md §1.2
            // <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>
            virtual.sources[0] = { ...virtual.sources[0], size: BigInt(source.size), ...(etag !== undefined ? { etag } : {}) };
          } else {
            virtual = await zarrifySource(url, source);
          }
        }
        const bytes = format === "phkv" ? writePhkv(virtual) : await writeVzip(virtual);
        const archive = await read(bytes);
        if (saved) await attempt(() => saved.put(name, bytes));
        return { archive, filename };
      })();
      opened.set(name, p);
      p.catch(() => {}); // reported by the requests that wait for it
    }
    return p;
  }

  return async function handle(request: Request): Promise<Response> {
    if (!request.url.startsWith(prefix)) return response(404, "not found");
    if (request.method !== "GET" && request.method !== "HEAD") {
      return response(405, "method not allowed", { Allow: "GET, HEAD" });
    }
    const path = new URL(request.url).pathname.slice(new URL(prefix).pathname.length);
    const m = path.match(/^(image|tiff|archive)\/([^/]+)\/(.*)$/);
    if (m === null) return response(404, "not found");
    const [, kind, id] = m;
    let key: string;
    let url: string;
    try {
      key = m[3].split("/").map(decodeURIComponent).join("/");
      url = new URL(decodeId(id)).href;
    } catch {
      return response(400, "invalid URL");
    }
    const head = request.method === "HEAD";
    const name = `${kind}/${url}`;
    const opening = open(name, kind, url);
    try {
      const built = await within(opening, pendingAfter).catch((e: unknown) => {
        if (opened.get(name) === opening) opened.delete(name);
        throw e;
      });
      if (built === PENDING) {
        return response(503, "still zarrifying; ask again", { "Retry-After": "0", [PENDING_HEADER]: "1" });
      }
      const { archive, filename } = built;
      if (key === ARCHIVE_KEY || key === PHKV_ARCHIVE_KEY) {
        return response(200, head ? null : archive.bytes, {
          "Content-Type": key === ARCHIVE_KEY ? "application/zip" : "application/octet-stream",
          "Content-Length": String(archive.bytes.length),
          "Content-Disposition": `attachment; filename="${filename.replaceAll('"', "")}"`,
        });
      }
      const entry = key === "" || key.endsWith("/") ? undefined : archive.lookup(key);
      if (entry === undefined) return response(404, `no key ${key}`);
      const size = archive.size(entry);
      const type = key.endsWith(".json") ? "application/json" : key.endsWith(".xml") ? "application/xml" : "application/octet-stream";
      const range = parseRange(request.headers.get("Range"), size);
      if (range === "unsatisfiable") {
        return response(416, "range not satisfiable", { "Content-Range": `bytes */${size}` });
      }
      const headers = { "Content-Type": type, "Accept-Ranges": "bytes" };
      if (range === undefined) {
        const body = head ? null : await archive.read(key);
        return response(200, body!, { ...headers, "Content-Length": String(size) });
      }
      const body = head ? null : await archive.read(key, range.start, range.end);
      return response(206, body!, {
        ...headers,
        "Content-Length": String(range.end - range.start),
        "Content-Range": `bytes ${range.start}-${range.end - 1}/${size}`,
      });
    } catch (e) {
      const message = (e as Error).message;
      if (e instanceof RefkvError && e.sourceChanged && opened.get(name) === opening) {
        opened.delete(name);
        if (saved) await attempt(() => saved.delete(name));
      }
      if (e instanceof RefkvError) {
        const status = e.errorClass === "request" ? 416 : e.errorClass === "resolution" ? 502 : 500;
        return response(status, message);
      }
      // a store profile the core refused names itself (SAFE's does not, as its zip form does not);
      // a rejection before one was chosen is the store's
      if (e instanceof StoreError && e.format !== undefined) {
        const title = storeTitle(e.format);
        return response(422, title === undefined ? message : `${title}: ${message}`);
      }
      if (e instanceof StoreError) return response(422, `store: ${message}`);
      if (e instanceof ImageError) return response(422, message);
      if (e instanceof StoreLimitError) return response(507, message);
      if (e instanceof StoreReadError) return response(502, message);
      if (e instanceof HttpResolutionError) {
        return response(502, message, e.noResponse ? { [ERROR_HEADER]: e.noResponse } : {});
      }
      return response(500, message);
    }
  };
}
