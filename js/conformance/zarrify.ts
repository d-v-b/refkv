// Zarrifies an image file, or a store (a URL ending in "/"), at an http(s)
// URL with the browser code, under Node, by spec/zarrify.md:
//   node js/conformance/zarrify.ts <url> <out.vzip> [--checksums] [--allow-private-hosts]
// A file or a store is read under the reader policy (spec/refkv.md §6.7
// <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#67-reader-policy>), which refuses
// private and special hosts unless --allow-private-hosts (UNSAFE; the harness serves
// its inputs from 127.0.0.1); every format is zarrified by the Rust core
// (rust/refkv-core, as WebAssembly), which plans the requests.
// Source 0 (or each store object's source) pins its size, and a file's its ETag
// when every response gave the same strong one; --checksums also records the
// CRC-32C of every range of a url source (spec/refkv.md §4.2
// <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>), reading its bytes.
// Prints a JSON summary; exits 3 (writing nothing) if the input is rejected.
// A store over the browser limit (Appendix A
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#appendix-a-conformance>) is a failure (exit
// 1), not a rejection.

import fs from "node:fs";
import { isStoreUrl, zarrifySource, zarrifyStore } from "../src/zarrify/index.ts";
import { ir } from "../src/zarrify/ir/wasm.ts";
import { openHttpSource } from "../src/zarrify/ir/source.ts";
import { openHttpStore, storeFetch } from "../src/zarrify/store.ts";
import { RefkvError } from "../src/archive.ts";
import { writeVzip } from "../src/writer.ts";

const args = process.argv.slice(2);
const checksums = args.includes("--checksums");
const allowPrivateHosts = args.includes("--allow-private-hosts");
const [url, out] = args.filter((a) => !a.startsWith("--"));
const UA = "refkv-zarrify (https://github.com/d-v-b/refkv)";
// The Hub's endpoint (spec/zarrify.md §1.5
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#15-listing-a-store>), as
// huggingface_hub reads it: the harness's proxy is one.
const hubEndpoint = process.env.HF_ENDPOINT || undefined;
// Some servers (Zenodo) refuse Node's default User-Agent ("node"); browsers
// send their own.
const nodeFetch = globalThis.fetch;
globalThis.fetch = (input, init) => {
  const headers = new Headers(init?.headers);
  if (!headers.has("User-Agent")) headers.set("User-Agent", UA);
  return nodeFetch(input, { ...init, headers });
};

// Transient statuses are retried too; what remains is the response. A refusal of
// the reader policy is not retried.
async function retryingFetch(send: (u: string, init?: RequestInit) => Promise<Response>, u: string, init?: RequestInit): Promise<Response> {
  for (let attempt = 0; ; attempt++) {
    try {
      const r = await send(u, init);
      if ((r.status === 429 || r.status >= 500) && attempt < 4) {
        await new Promise((res) => setTimeout(res, 1000 * 2 ** attempt));
        continue;
      }
      return r;
    } catch (e) {
      if (attempt >= 4 || e instanceof RefkvError) throw e;
      await new Promise((res) => setTimeout(res, 1000 * 2 ** attempt));
    }
  }
}

const REJECTIONS = /^(TiffError|Nd2Error|LVError|DicomError|NiftiError|ImsError|ImageError|StoreError|N5Error|Zarr2Error|OmeZarrError|SafeError|CziError)$/;
let requests = 0;
const t0 = performance.now();
try {
  let virtual;
  await ir(); // the host rules (`isStoreUrl`) are the core's
  if (isStoreUrl(url)) {
    const policy = { allowPrivateHosts };
    const send = storeFetch(url, policy, { "User-Agent": UA });
    const store = await openHttpStore(url, {
      policy,
      ...(hubEndpoint ? { hubEndpoint } : {}),
      fetch: (u, i) => {
        requests++;
        return retryingFetch(send, u, i);
      },
    });
    virtual = await zarrifyStore(store, { checksums });
  } else {
    // retries (429, 5xx, network errors) are the source's
    const source = await openHttpSource(url, {
      policy: { allowPrivateHosts },
      headers: { "User-Agent": UA },
      ...(hubEndpoint ? { hubEndpoint } : {}),
    });
    virtual = await zarrifySource(url, source, { checksums });
    requests = source.requests;
  }
  fs.writeFileSync(out, await writeVzip(virtual));
  console.log(JSON.stringify({ format: virtual.format, requests, ms: Math.round(performance.now() - t0), ...virtual.summary }));
} catch (e) {
  if (!(e instanceof Error) || !REJECTIONS.test(e.constructor.name)) throw e;
  console.error(`rejected: ${e.constructor.name}: ${e.message}`);
  process.exitCode = 3;
}
