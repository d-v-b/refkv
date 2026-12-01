/**
 * @file Strict RFC 3986 handling for refkv `url` sources (spec §5
 * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>), and the
 * IMF-fixdate format used by `modified_not_after` pins (spec §5.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#52-reading-over-http>).
 *
 * The WHATWG `URL` parser repairs and normalizes invalid input, which the
 * spec does not allow, so references are validated and resolved by the Rust core's rules
 * (rust/refkv-uri), from their own small wasm32 module (rust/refkv-uri-wasm), so that every host
 * reads a reference alike.
 */

import { URI_WASM } from "#uriwasm";

// RFC 3986 Appendix B, of any string (`s`: a fragment may hold a newline): the parts the HTTP
// rules below read
const SPLIT =
  /^(?:([^:/?#]+):)?(?:\/\/([^/?#]*))?([^?#]*)(?:\?([^#]*))?(?:#(.*))?$/s;

interface Parts {
  scheme?: string;
  authority?: string;
  path: string;
  query?: string;
  fragment?: string;
}

function split(ref: string): Parts {
  const m = ref.match(SPLIT)!;
  return {
    scheme: m[1],
    authority: m[2],
    path: m[3],
    query: m[4],
    fragment: m[5],
  };
}

/** The C-ABI of rust/refkv-uri-wasm. */
interface UriExports {
  memory: WebAssembly.Memory;
  uri_alloc(n: number): number;
  uri_out(): number;
  uri_is_reference(r: number, nr: number): number;
  uri_resolve(b: number, nb: number, r: number, nr: number): bigint;
}

let instance: UriExports | undefined;

/** refkv-uri's module, instantiated synchronously on first use: it is small, and inlined. */
function uri(): UriExports {
  instance ??= new WebAssembly.Instance(new WebAssembly.Module(URI_WASM), {}).exports as unknown as UriExports;
  return instance;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** Copies `s`, as UTF-8, into a buffer the module allocates (and the next call takes): its
 * pointer and length. */
function put(w: UriExports, s: string): [number, number] {
  const bytes = encoder.encode(s);
  const p = w.uri_alloc(bytes.length) >>> 0;
  new Uint8Array(w.memory.buffer, p, bytes.length).set(bytes);
  return [p, bytes.length];
}

/** Does `ref` match the RFC 3986 `URI-reference` rule exactly (the core's
 * `refkv_uri::is_uri_reference`)? */
export function isUriReference(ref: string): boolean {
  const w = uri();
  return w.uri_is_reference(...put(w, ref)) === 1;
}

/**
 * Resolves `ref` against `base` as spec §5
 * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table> says (RFC 3986 §5.2.2,
 * with a dot segment written with `%2E` removed too: the core's `refkv_uri::resolve`). Throws if `ref` is not a
 * valid URI reference or `base` not an absolute URI.
 */
export function resolveReference(base: string, ref: string): string {
  const w = uri();
  const [b, nb] = put(w, base);
  const [r, nr] = put(w, ref);
  const n = Number(w.uri_resolve(b, nb, r, nr));
  const text = decoder.decode(new Uint8Array(w.memory.buffer, w.uri_out() >>> 0, Math.abs(n)));
  if (n < 0) throw new Error(text);
  return text;
}

export function getScheme(url: string): string | undefined {
  return split(url).scheme?.toLowerCase();
}

/**
 * Checks the URL rules of spec §5.2
 * <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#52-reading-over-http> for an http(s)
 * URL: no userinfo, a non-empty host, and a port of at most 65535. Throws if they fail.
 */
export function checkHttpUrl(url: string) {
  const { authority } = split(url);
  if (authority === undefined || authority === "") {
    throw new Error(`${url}: empty or absent host`);
  }
  if (authority.includes("@")) throw new Error(`${url}: userinfo in URL`);
  const hostPort = authority.match(/^(\[[^\]]*\]|[^:]*)(?::(.*))?$/)!;
  if (hostPort[1] === "") throw new Error(`${url}: empty host`);
  const port = hostPort[2];
  if (port !== undefined && port !== "") {
    if (!/^[0-9]+$/.test(port) || Number(port) > 65535) {
      throw new Error(`${url}: invalid port ${JSON.stringify(port)}`);
    }
  }
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

/**
 * Seconds since the Unix epoch for an IMF-fixdate (RFC 9110 §5.6.7), or
 * `undefined` if `value` is not one. Names are case-sensitive, the day name
 * must match the date, and a second of 60 counts as the following second
 * (spec §5.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#52-reading-over-http>).
 */
export function parseImfFixdate(value: string | null): number | undefined {
  if (value === null) return undefined;
  const m = value.match(
    /^([A-Za-z]{3}), (\d{2}) ([A-Za-z]{3}) (\d{4}) (\d{2}):(\d{2}):(\d{2}) GMT$/,
  );
  if (m === null) return undefined;
  const month = MONTHS.indexOf(m[3]);
  if (!DAYS.includes(m[1]) || month === -1) return undefined;
  const [day, year, hour, minute, second] = [m[2], m[4], m[5], m[6], m[7]].map(
    Number,
  );
  if (hour > 23 || minute > 59 || second > 60) return undefined;
  const date = new Date(0);
  date.setUTCFullYear(year, month, day);
  date.setUTCHours(hour, minute, second === 60 ? 59 : second);
  if (date.getUTCDate() !== day || date.getUTCMonth() !== month) {
    return undefined; // e.g. 31 Feb
  }
  if (DAYS[date.getUTCDay()] !== m[1]) return undefined;
  return Math.floor(date.getTime() / 1000) + (second === 60 ? 1 : 0);
}

/** Formats seconds since the epoch as an IMF-fixdate, or throws if the year is outside 1–9999. */
export function formatImfFixdate(seconds: bigint): string {
  const date = new Date(0);
  date.setUTCSeconds(Number(seconds));
  const year = date.getUTCFullYear();
  if (!Number.isFinite(date.getTime()) || year < 1 || year > 9999) {
    throw new Error("modified_not_after cannot be written as an HTTP-date");
  }
  const pad = (n: number, w = 2) => String(n).padStart(w, "0");
  return (
    `${DAYS[date.getUTCDay()]}, ${pad(date.getUTCDate())} ` +
    `${MONTHS[date.getUTCMonth()]} ${pad(year, 4)} ${pad(date.getUTCHours())}:` +
    `${pad(date.getUTCMinutes())}:${pad(date.getUTCSeconds())} GMT`
  );
}
