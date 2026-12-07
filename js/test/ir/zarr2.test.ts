// Zarr v2 stores through the Rust core (src/zarrify/ir/store.ts, rust/refkv-core/src/formats/zarr2/mod.rs):
// on every Zarr v2 fixture store, the core accepts what the frozen TypeScript twin accepts and
// writes its hierarchy outside `refkv_source` (each reference to the same object URL, its size
// pinned), and rejects what it rejects, as a StoreError; every object of the store is referenced
// whole by some entry (under `refkv_source/objects/` when no other entry does) or listed as empty,
// and the ignored keys a listing records are the member `ignored` of `refkv_source`'s source metadata.
// A store the chooser refuses names the store format, and a run refuses another format's chooser.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { isDeepStrictEqual } from "node:util";
import { fileURLToPath } from "node:url";
import { directoryStore } from "../../conformance/directory_store.ts";
import { virtualizeStore as referenceStore } from "../../../conformance/zarrify/reference/ts/index.ts";
import { STORES_REVISION as FROZEN } from "../../../conformance/zarrify/reference/ts/revision.ts";
import { currentNames, SOURCE_NODE as LEGACY_NODE } from "../../../conformance/zarrify/reference/ts/legacy.ts";
import { zarrifyStore } from "../../src/zarrify/index.ts";
import { StoreError } from "../../src/zarrify/store.ts";
import { irStoreChoose, zarrifyStoreIr } from "../../src/zarrify/ir/store.ts";
import type { ArchiveDesc } from "../../src/writer.ts";
import { REVISED } from "../revised.ts";
import { unreferenced } from "./compare.ts";
import { fixtures } from "../../src/paths_node.ts";

const FIXTURES = fileURLToPath(fixtures("zarr2"));

/** The entries outside refkv_source/ (the frozen twin's, given `legacy`, outside its vzip_source/,
 * its documents read with the current names): documents parsed (the frozen root's revision read
 * as the current one), references as (object URL, pinned size, offset, length). */
function hierarchy(desc: ArchiveDesc, legacy = false): Map<string, unknown> {
  const out = new Map<string, unknown>();
  for (const e of desc.entries) {
    if (e.key.startsWith("refkv_source/") || (legacy && e.key.startsWith(`${LEGACY_NODE}/`))) continue;
    if ("ranges" in e) {
      out.set(e.key, e.ranges.map((r) => {
        assert.ok(!("data" in r));
        const s = desc.sources[r.source];
        return [s.url, s.size, r.offset, r.length];
      }));
    } else {
      const parsed = JSON.parse(new TextDecoder().decode(e.bytes));
      const json = (legacy ? currentNames(parsed) : parsed) as { attributes?: { refkv_zarrified?: { revision?: number } } };
      const prop = json.attributes?.refkv_zarrified;
      if (e.key === "zarr.json" && prop?.revision === FROZEN) delete prop.revision;
      out.set(e.key, json);
    }
  }
  return out;
}

test("the core zarrifies every Zarr v2 fixture store as the frozen twin does, and references its objects", async () => {
  let accepted = 0;
  for (const name of fs.readdirSync(FIXTURES).sort()) {
    if (REVISED.has(name)) continue;
    const url = `https://data.test/zarr2/${name}/`;
    const ref = await referenceStore(directoryStore(FIXTURES + name, url)).catch((e: Error) => e);
    const ir = await zarrifyStore(directoryStore(FIXTURES + name, url)).catch((e: Error) => e);
    if (ref instanceof Error) {
      assert.ok(ir instanceof StoreError, `${name}: the twin rejects (${ref.message}), the core gives ${ir}`);
      continue;
    }
    assert.ok(!(ir instanceof Error), `${name}: ${ir}`);
    accepted++;
    assert.equal(ir.format, "zarr2");
    assert.ok(isDeepStrictEqual(hierarchy(ir), hierarchy(ref, true)), name);
    assert.deepEqual(unreferenced(ir, url, directoryStore(FIXTURES + name, url).objects), [], name);
    const source = ir.entries.find((e) => e.key === "refkv_source/zarr.json") as { bytes: Uint8Array } | undefined;
    const own = source && JSON.parse(new TextDecoder().decode(source.bytes)).attributes.refkv_zarrified.zarr2;
    assert.equal(own?.ignored, undefined, name); // a directory records no ignored key
  }
  assert.ok(accepted >= 14, `${accepted}`);
});

test("the ignored keys a listing records are refkv_source's member ignored, in UTF-8 byte order", async () => {
  for (const [ignored, want] of [[[], undefined], [["b//c", "./x", "\u00e9/.."], ["./x", "b//c", "\u00e9/.."]]] as const) {
    const store = directoryStore(FIXTURES + "zarr2_hierarchy", "https://data.test/h/");
    store.ignored = [...ignored];
    const v = await zarrifyStore(store);
    const e = v.entries.find((x) => x.key === "refkv_source/zarr.json") as { bytes: Uint8Array } | undefined;
    const own = e && JSON.parse(new TextDecoder().decode(e.bytes)).attributes.refkv_zarrified.zarr2;
    assert.deepEqual(own?.ignored, want);
    assert.ok(!v.entries.some((x) => x.key === "refkv_source/ignored.json"));
  }
});

test("a store whose root document the chooser cannot read is refused naming the store format", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "refkv-zarr2-"));
  try {
    fs.writeFileSync(path.join(root, ".zgroup"), '{"zarr_format": 2}');
    fs.writeFileSync(path.join(root, ".zattrs"), "{not json");
    const e = await zarrifyStore(directoryStore(root, "https://data.test/u/")).catch((e: Error) => e);
    assert.ok(e instanceof StoreError, `${e}`);
    assert.match(e.message, /the profile could not be chosen/);
    assert.equal(e.format, "zarr2");
  } finally {
    fs.rmSync(root, { recursive: true });
  }
});

test("a store run given the chooser of another store format is refused", async () => {
  const ome = fileURLToPath(fixtures("ome-zarr")) + "ome_zarr_image_2d";
  const chosen = await irStoreChoose(directoryStore(ome, "https://data.test/o/"));
  assert.ok(chosen !== undefined);
  try {
    assert.equal(chosen.profile, "ome-zarr");
    const store = directoryStore(FIXTURES + "zarr2_hierarchy", "https://data.test/h/");
    await assert.rejects(zarrifyStoreIr("n5", store, { chosen }), /a store run of n5 given the chooser of ome-zarr/);
  } finally {
    chosen.free();
  }
});
