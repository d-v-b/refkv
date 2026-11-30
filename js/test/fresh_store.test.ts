// A store the caller lists itself, zarrified as the first use of the core in its process (each
// test file is one): zarrifyStore instantiates the core before it chooses the store's profile, a
// rule of the core.

import assert from "node:assert/strict";
import { test } from "node:test";
import { zarrifyStore } from "../src/zarrify/index.ts";
import type { Store } from "../src/zarrify/store.ts";

test("zarrifyStore instantiates the core before it chooses a listed store's profile", async () => {
  const group = new TextEncoder().encode('{"zarr_format": 2}');
  const store: Store = {
    url: "https://data.test/s/",
    objects: new Map([[".zgroup", group.length]]),
    listed: 1,
    requests: 0,
    read: async () => group,
    readRange: async (_key: string, offset: number, length: number) => group.subarray(offset, offset + length),
  };
  const z = await zarrifyStore(store);
  assert.equal(z.format, "zarr2");
});
