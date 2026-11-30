// `#uriwasm` in a bundle (package.json "imports"): the bytes of refkv-uri's wasm32 module
// (rust/refkv-uri-wasm), which build.mjs inlines as `__REFKV_URI_WASM__` (base64), so that
// js/src/uri.ts instantiates it synchronously, with no request.

declare const __REFKV_URI_WASM__: string;

export const URI_WASM: Uint8Array<ArrayBuffer> = Uint8Array.from(atob(__REFKV_URI_WASM__), (c) => c.charCodeAt(0));
