// The zarrifiers' pins and range checksums (spec/zarrify.md §1.2
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#12-input>, §1.4
// <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>;
// spec/refkv.md §4.2 <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#42-range>, §5.1
// <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#51-pins>): the twin of
// python/tests/test_zarrify_pins.py.

import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { directoryStore } from "../conformance/directory_store.ts";
import { crc32c } from "../src/deflate.ts";
import { EtagLog } from "../src/http.ts";
import { addChecksums, zarrifyImage, zarrifyStore } from "../src/zarrify/index.ts";
import { blockReader } from "../src/zarrify/common.ts";

const FIXTURES = new URL("../../fixtures/", import.meta.url);
const read = (rel: string) => new Uint8Array(fs.readFileSync(new URL(rel, FIXTURES)));

async function image(rel: string, etag: string | undefined, checksums: boolean) {
  const bytes = read(rel);
  const reader = async (o: number, n: number) => bytes.subarray(o, o + n);
  const v = await zarrifyImage(`https://data.test/${rel}`, blockReader(reader, bytes.length), bytes.length, reader,
    { etag: () => etag, checksums });
  return { v, bytes };
}

test("pins sources and checksums ranges", async () => {
  const cases: [string, string | undefined, boolean][] = [
    ["tiff/tczyx_uint16_deflate.ome.tif", undefined, false],
    ["tiff/tczyx_uint16_deflate.ome.tif", '"fixed"', true],
    ["tiff/jpeg_ycbcr.tif", '"fixed"', true], // has data sources (shared JPEG tables)
  ];
  for (const [rel, etag, checksums] of cases) {
    const { v, bytes } = await image(rel, etag, checksums);
    assert.deepEqual(v.sources[0], { url: `https://data.test/${rel}`, size: BigInt(bytes.length), ...(etag ? { etag } : {}) });
    for (const e of v.entries) {
      if (!("ranges" in e)) continue;
      for (const r of e.ranges) {
        if ("data" in r) continue;
        const want = checksums && r.source === 0
          ? crc32c(bytes.subarray(Number(r.offset), Number(r.offset + r.length)))
          : undefined;
        assert.equal(r.crc32c, want, `${rel} ${e.key}`);
      }
    }
  }
  // A store input: every source pins its object's size.
  const dir = new URL("zarr2/zarr2_dtypes/", FIXTURES);
  for (const checksums of [false, true]) {
    const v = await zarrifyStore(directoryStore(fileURLToPath(dir), "https://data.test/s/"), { checksums });
    assert.ok(v.sources.length > 0);
    for (const s of v.sources) {
      const body = new Uint8Array(fs.readFileSync(new URL(s.url!.slice("https://data.test/s/".length), dir)));
      assert.equal(s.size, BigInt(body.length));
    }
    for (const e of v.entries) {
      if (!("ranges" in e)) continue;
      const [r] = e.ranges as { source: number; crc32c?: number }[];
      const body = new Uint8Array(fs.readFileSync(new URL(v.sources[r.source].url!.slice("https://data.test/s/".length), dir)));
      assert.equal(r.crc32c, checksums ? crc32c(body) : undefined, e.key);
    }
  }
});

test("a range read in pieces has the CRC-32C of its bytes", async () => {
  const data = Uint8Array.from({ length: 1000 }, (_, i) => (i * 7) % 251);
  for (const [offset, length, block] of [[0, 1000, 1000], [0, 1000, 7], [3, 500, 64], [10, 0, 4], [999, 1, 1]]) {
    const asked: number[] = [];
    const desc = {
      sources: [{ url: "https://h.example/f" }],
      entries: [{ key: "k", ranges: [{ source: 0, offset: BigInt(offset), length: BigInt(length) }] }],
    } as unknown as Parameters<typeof addChecksums>[0];
    await addChecksums(desc, async (_u, o, n) => {
      asked.push(n);
      return data.subarray(o, o + n);
    }, block);
    const [r] = (desc.entries[0] as { ranges: { crc32c?: number }[] }).ranges;
    assert.equal(r.crc32c, crc32c(data.subarray(offset, offset + length)), `${offset} ${length} ${block}`);
    assert.ok(asked.every((n) => n <= block) && asked.reduce((a, n) => a + n, 0) === length);
  }
});

test("an ETag pin needs the same strong ETag on every response", () => {
  const cases: [(string | null)[], string | undefined][] = [
    [['"a"', '"a"'], '"a"'],
    [['"a"', null], undefined], // some responses have none
    [["W/\"a\""], undefined], // weak
    [[null], undefined],
  ];
  for (const [seen, want] of cases) {
    const log = new EtagLog();
    for (const e of seen) log.saw(e);
    assert.equal(log.pin(), want, JSON.stringify(seen));
  }
});

test("fails when the ETag changes while reading", () => {
  const log = new EtagLog();
  log.saw('"v1"');
  assert.throws(() => log.saw('"v2"'), /changed while it was read/);
});

test("a sharded array's ranges are joined only without checksums", async () => {
  // spec/zarrify.md §2.1 <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards>:
  // the host tells the core whether it records checksums (vz_run_output's flags, bit 1)
  for (const checksums of [false, true]) {
    const { v } = await image("flac/flac_blocks.flac", undefined, checksums);
    assert.equal((v.summary as { joinRanges?: boolean }).joinRanges, !checksums);
  }
});
