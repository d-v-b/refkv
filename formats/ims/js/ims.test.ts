import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { zarrifyImage } from "../../../js/src/zarrify/index.ts";
import { ImageError } from "../../../js/src/zarrify/common.ts";
import { zarrifyIr } from "../../../js/src/zarrify/ir/run.ts";
import { readerSource } from "../../../js/src/zarrify/ir/source.ts";
import { fixtures } from "../../../js/src/paths_node.ts";

const FIXTURES = fixtures("ims");

async function zarrify(name: string) {
  const bytes = new Uint8Array(fs.readFileSync(new URL(name, FIXTURES)));
  return zarrifyImage(`https://data.test/${name}`, async (o, n) => bytes.subarray(o, o + n), bytes.length);
}

test("zarrifies the synthetic IMS files", async () => {
  const cases: [string, object][] = [
    ["ims_earliest_uint16_deflate.ims", { levels: 2, sizes: { t: 2, c: 2, z: 5, y: 12, x: 14 }, dataType: "uint16", compressed: [true, true], channels: ["DAPI", "GFP"] }],
    ["ims_latest_uint8.ims", { levels: 3, sizes: { t: 1, c: 3, z: 4, y: 9, x: 11 }, dataType: "uint8", channels: ["red", "Channel 1", "far red"] }],
    ["ims_latest_float32_be.ims", { sizes: { t: 3, c: 1, z: 1, y: 7, x: 9 }, dataType: "float32", compressed: [true] }],
    ["ims_latest_dense_links.ims", { sizes: { t: 50, c: 1, z: 1, y: 2, x: 3 }, chunks: 50 }],
    ["ims_latest_huge_attribute.ims", { levels: 2, channels: ["Kanal α", "Kanal β"] }],
    ["ims_latest_paged.ims", { sizes: { t: 1, c: 1, z: 1, y: 80, x: 63 }, chunkShape: [1, 1, 2], chunks: 64 }],
    ["ims_latest_soft_links.ims", { sizes: { t: 1, c: 2, z: 1, y: 5, x: 6 }, channels: ["first", "second"] }],
    ["ims_small_k.ims", { sizes: { t: 1, c: 5, z: 3, y: 5, x: 6 }, chunks: 133 }],
    ["ims_2d_no_metadata.ims", { sizes: { t: 1, c: 1, z: 1, y: 5, x: 6 }, dataType: "int16", channels: ["Channel 0"] }],
    ["ims_2d_deep_chunks.ims", { sizes: { t: 1, c: 1, z: 1, y: 5, x: 6 }, chunkShape: [4, 8, 8], chunks: 1 }],
    ["ims_latest_extensible.ims", { sizes: { t: 1, c: 1, z: 2, y: 6, x: 7 }, dataType: "uint16", chunks: 3 }],
    ["ims_latest_table_color.ims", { sizes: { t: 1, c: 15, z: 1, y: 3, x: 4 }, dataType: "uint8" }],
    ["ims_latest_btree2.ims", { sizes: { t: 1, c: 1, z: 2, y: 6, x: 7 }, chunkShape: [1, 2, 2], compressed: [true], chunks: 23 }],
  ];
  for (const [name, expected] of cases) {
    const v = await zarrify(name);
    assert.equal(v.format, "ims");
    assert.deepEqual({ ...v.summary, ...expected }, v.summary, name);
  }
  // Every channel's color: in TableColor mode the top of the lookup table, else the base
  // color, else the table, else white (formats/ims/spec.md §4
  // <https://github.com/d-v-b/refkv/blob/main/formats/ims/spec.md#4-output>).
  const colors: [string, string[]][] = [
    ["ims_latest_uint8.ims", ["FF0000", "808080", "FFFFFF"]],
    ["ims_latest_table_color.ims", ["00FF00", "0000FF", "FF00FF", "FF0000", "808080", "FFFFFF", "FFFFFF", "FFFFFF",
      "FFFFFF", "FFFFFF", "00FFFF", "FFFF00", "FFFFFF", "FFFFFF", "FFFFFF"]],
  ];
  for (const [name, expected] of colors) {
    const root = (await zarrify(name)).entries.find((e) => e.key === "zarr.json");
    assert.ok(root && "bytes" in root);
    const omero = JSON.parse(new TextDecoder().decode(root.bytes)).attributes.ome.omero;
    assert.deepEqual(omero.channels.map((c: { color: string }) => c.color), expected, name);
  }
  // The time step is the mean interval between the first and last time points.
  const v = await zarrify("ims_latest_float32_be.ims");
  const root = v.entries.find((e) => e.key === "zarr.json");
  assert.ok(root && "bytes" in root);
  const ms = JSON.parse(new TextDecoder().decode(root.bytes)).attributes.ome.multiscales[0];
  assert.deepEqual(ms.datasets[0].coordinateTransformations, [
    { type: "scale", scale: [0.125, 1.5, 1.5] },
    { type: "translation", translation: [0, 4, -5] },
  ]);
});

for (const [name, message] of [
  ["ims_reject_not_imaris.ims", /not an Imaris file/],
  ["ims_reject_blosc.ims", /filters \[32001\]/],
  ["ims_reject_fill_value.ims", /fill value/],
  ["ims_reject_size_mismatch.ims", /differ in size/],
  ["ims_reject_imagesize_vlen.ims", /ImageSizeX is not a string/],
  ["ims_reject_relative_soft_link.ims", /relative path/],
  ["ims_reject_raw_edges_image.ims", /a chunk's filter mask is not 0/],
] as const) {
  test(`rejects ${name}`, async () => {
    // by the IMS profile named: sniffed, an HDF5 file that is not an Imaris file is the HDF5 profile's
    const bytes = new Uint8Array(fs.readFileSync(new URL(name, FIXTURES)));
    const source = readerSource(async (o, n) => bytes.subarray(o, o + n), bytes.length);
    await assert.rejects(zarrifyIr("ims", `https://data.test/${name}`, source),
      (e) => e instanceof ImageError && message.test(e.message));
  });
}
