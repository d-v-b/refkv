// N5 stores through the Rust core in the browser's host (src/zarrify/ir/store.ts): every
// accepted fixture store gives the frozen TypeScript N5 zarrifier's hierarchy outside
// refkv_source (conformance/zarrify/reference/ts/n5, revision 25), the same references, and
// every object of the store referenced whole (under refkv_source/objects/ when no other entry
// does) or listed as empty; every rejected one is rejected by both.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { directoryStore } from "../../conformance/directory_store.ts";
import { virtualizeStore as referenceStore } from "../../../conformance/zarrify/reference/ts/index.ts";
import { STORES_REVISION as FROZEN } from "../../../conformance/zarrify/reference/ts/revision.ts";
import { currentNames, SOURCE_NODE as LEGACY_NODE } from "../../../conformance/zarrify/reference/ts/legacy.ts";
import { zarrifyStore } from "../../src/zarrify/index.ts";
import { StoreError } from "../../src/zarrify/store.ts";
import type { ArchiveDesc } from "../../src/writer.ts";
import { unreferenced } from "./compare.ts";
import { fixtures } from "../../src/paths_node.ts";

const FIXTURES = fileURLToPath(fixtures("n5"));
const URL_OF = (name: string) => `https://data.test/n5/${name}/`;
const STORES = fs.readdirSync(FIXTURES).filter((n) => fs.statSync(FIXTURES + n).isDirectory()).sort();

/** The entries outside refkv_source (given `frozen`, the frozen twin's, outside its vzip_source,
 * its documents read with the current names): documents parsed (a root recording `frozen` read
 * at the current revision), references as (url, size) of their source. */
function hierarchy(desc: ArchiveDesc, frozen?: number): Map<string, unknown> {
  const out = new Map<string, unknown>();
  for (const e of desc.entries) {
    if (e.key.startsWith("refkv_source/") || (frozen !== undefined && e.key.startsWith(`${LEGACY_NODE}/`))) continue;
    if ("ranges" in e) {
      out.set(e.key, e.ranges.map((r) => ("source" in r ? [desc.sources[r.source].url, desc.sources[r.source].size, r.offset, r.length] : r)));
    } else {
      const parsed = JSON.parse(new TextDecoder().decode(e.bytes));
      // the frozen twin's documents, read with the current names
      const json = (frozen !== undefined ? currentNames(parsed) : parsed) as { attributes?: { refkv_zarrified?: { revision?: number } } };
      const prop = json.attributes?.refkv_zarrified;
      if (frozen !== undefined && prop?.revision === frozen) delete prop.revision;
      out.set(e.key, json);
    }
  }
  return out;
}

test("N5 stores through the core have the frozen zarrifier's hierarchy and reference every object", async () => {
  let accepted = 0;
  for (const name of STORES) {
    if (name.startsWith("n5_reject_")) continue;
    const want = await referenceStore(directoryStore(FIXTURES + name, URL_OF(name)));
    const got = await zarrifyStore(directoryStore(FIXTURES + name, URL_OF(name)));
    assert.equal(got.format, "n5", name);
    assert.ok(isDeepStrictEqual(hierarchy(got), hierarchy(want, FROZEN)), name);
    assert.deepEqual(unreferenced(got, URL_OF(name), directoryStore(FIXTURES + name, URL_OF(name)).objects), [], name);
    accepted++;
  }
  assert.equal(accepted, 17);
});

test("under a root dataset, the other objects are plain keys of refkv_source/objects/", async () => {
  // formats/n5/spec.md §6 <https://github.com/d-v-b/refkv/blob/main/formats/n5/spec.md#6-other-objects>:
  // no node is a child of the root array; the empty block is listed as empty under refkv_source
  for (const name of ["n5_root_dataset_objects", "n5_root_dataset_empty_block"]) {
    const v = await zarrifyStore(directoryStore(FIXTURES + name, URL_OF(name)));
    const keys = v.entries.map((e) => e.key);
    assert.deepEqual(keys.filter((k) => k.endsWith("zarr.json") && !k.startsWith("refkv_source/")), ["zarr.json"], name);
    assert.deepEqual(unreferenced(v, URL_OF(name), directoryStore(FIXTURES + name, URL_OF(name)).objects), [], name);
  }
  const v = await zarrifyStore(directoryStore(FIXTURES + "n5_root_dataset_objects", URL_OF("x")));
  assert.ok(v.entries.some((e) => e.key === "refkv_source/objects/README" && "ranges" in e));
});

test("a store whose hierarchy references no object has the source of each object it references under refkv_source", async () => {
  const dir = fs.mkdtempSync(`${fs.realpathSync(os.tmpdir())}/n5-`);
  const attributes = '{"dimensions": [4], "blockSize": [2], "dataType": "uint8", "compression": {"type": "raw"}}';
  fs.writeFileSync(`${dir}/attributes.json`, attributes);
  const v = await zarrifyStore(directoryStore(dir, "https://data.test/n5/none/"));
  assert.deepEqual(v.sources, [{ url: "https://data.test/n5/none/attributes.json", size: BigInt(attributes.length) }]);
  assert.deepEqual(v.entries.filter((e) => "ranges" in e).map((e) => e.key), ["refkv_source/objects/attributes.json"]);
  fs.rmSync(dir, { recursive: true });
});

test("a read that fails fails the run, and no other read of its batch starts after it", async () => {
  const objects = new Map<string, number>([["attributes.json", 2]]);
  for (let k = 0; k < 50; k++) objects.set(`g${k}/attributes.json`, 2);
  let reads = 0;
  const store = {
    url: "https://data.test/n5/failing/", objects, listed: objects.size, requests: 0, concurrency: 2,
    async read(key: string) {
      reads++;
      if (key !== "attributes.json") throw new Error("connection reset");
      return new TextEncoder().encode("{}");
    },
  };
  await assert.rejects(zarrifyStore(store), /connection reset/);
  assert.ok(reads <= 3, `${reads} reads`);
});

test("N5 stores the frozen zarrifier rejects, the core rejects", async () => {
  for (const name of STORES.filter((n) => n.startsWith("n5_reject_"))) {
    await assert.rejects(referenceStore(directoryStore(FIXTURES + name, URL_OF(name))), name);
    await assert.rejects(zarrifyStore(directoryStore(FIXTURES + name, URL_OF(name))), (e) => e instanceof StoreError, name);
  }
});
