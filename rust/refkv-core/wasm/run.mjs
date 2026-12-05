// Runs the parsers built for wasm32 (rust/refkv-core, `just ir-wasm`) on local files
// from Node: the host reads the ranges each step asks for and feeds them. Prints
// one JSON line per file: the IR's element and run counts, the checker's verdict,
// its digest and the facts (or the rejection), and the rounds, ranges and bytes read.
// Usage: node rust/refkv-core/wasm/run.mjs [--wasm <refkv_core.wasm>] <file>...
import { openSync, readSync, fstatSync, readFileSync, closeSync } from "node:fs";

const args = process.argv.slice(2);
let wasmPath = new URL("../../target/web/refkv_core.wasm", import.meta.url);
if (args[0] === "--wasm") { wasmPath = args[1]; args.splice(0, 2); }
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const w = instance.exports;
const text = (n) => new TextDecoder().decode(new Uint8Array(w.memory.buffer, w.vz_out(), n));

// The format's name, chosen by the core's chooser (`vz_choose_*`, src/run/choose.rs) from the
// file's first bytes and what its detectors read; a file of no format is tried as CZI, whose parser
// rejects it; a choice the chooser rejects is `{ rejected }`.
function format(fd, size) {
  const head = new Uint8Array(Math.min(65600, size));
  const n = readSync(fd, head, 0, head.length, 0);
  const c = w.vz_choose_new(put(head.subarray(0, n)), n, BigInt(size));
  try {
    for (;;) {
      const r = Number(w.vz_choose_step(c));
      if (r < 0) return { rejected: text(-r) };
      const step = JSON.parse(text(r));
      if (step.read === undefined) return step.chosen ?? "czi";
      for (const [o, len] of step.read) {
        const ptr = w.vz_alloc(len);
        readSync(fd, new Uint8Array(w.memory.buffer, ptr, len), 0, len, o);
        w.vz_choose_feed(c, BigInt(o), ptr, len);
      }
    }
  } finally {
    w.vz_choose_free(c);
  }
}

function put(bytes) {
  const ptr = w.vz_alloc(bytes.length);
  new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
  return ptr;
}

for (const file of args) {
  const fd = openSync(file, "r");
  const size = fstatSync(fd).size;
  const t0 = performance.now();
  const chosen = format(fd, size);
  if (typeof chosen !== "string") {
    closeSync(fd);
    console.log(JSON.stringify({ file, ...chosen, rounds: 0, ranges: 0, bytes: 0, ms: Math.round(performance.now() - t0) }));
    continue;
  }
  const name = new TextEncoder().encode(chosen);
  const p = w.vz_new(put(name), name.length, BigInt(size));
  if (p === 0) throw new Error(`${file}: no parser for ${chosen}`);
  let rounds = 0, ranges = 0, bytes = 0, out = null;
  for (;;) {
    const r = Number(w.vz_step(p));
    if (r < 0) { out = { rejected: text(-r) }; break; }
    if (r === 0) break;
    const n = r - 1;
    rounds++;
    const view = new DataView(w.memory.buffer, w.vz_out(), n);
    const batch = [];
    for (let k = 0; k < n; k += 16) batch.push([view.getBigUint64(k, true), view.getBigUint64(k + 8, true)]);
    for (const [o, len] of batch) {
      const m = Number(len);
      const ptr = w.vz_alloc(m);
      readSync(fd, new Uint8Array(w.memory.buffer, ptr, m), 0, m, Number(o));
      w.vz_feed(p, o, ptr, m);
      ranges++; bytes += m;
    }
  }
  if (out === null) {
    const n = Number(w.vz_finish(p));
    out = n < 0 ? { rejected: text(-n) } : JSON.parse(text(n));
  }
  closeSync(fd);
  console.log(JSON.stringify({ file, ...out, rounds, ranges, bytes, ms: Math.round(performance.now() - t0) }));
}
