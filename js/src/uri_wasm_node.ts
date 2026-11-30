// `#uriwasm` under Node (package.json "imports"): the bytes of refkv-uri's wasm32 module
// (rust/refkv-uri-wasm), read from rust/target/web (`just js::wasm` builds it), or from the file
// $REFKV_URI_WASM names.

import { readFileSync } from "node:fs";

const at = process.env.REFKV_URI_WASM || new URL("../../rust/target/web/refkv_uri.wasm", import.meta.url);

let bytes: Uint8Array;
try {
  bytes = readFileSync(at);
} catch (e) {
  throw new Error(`cannot read refkv-uri's wasm module ${String(at)} (build it with \`just js::wasm\`): ${(e as Error).message}`);
}

export const URI_WASM: Uint8Array<ArrayBuffer> = new Uint8Array(bytes);
