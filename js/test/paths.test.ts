// The Node helper (src/paths_node.ts) and tools/paths.py name the same files: every kind's `each`,
// names, paths and order, and a fixture by its key.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { each, fixture, rel, ROOT } from "../src/paths_node.ts";

const root = fileURLToPath(ROOT);
const python = (...args: string[]): string =>
  execFileSync(process.env.PYTHON ?? "python3", [`${root}tools/paths.py`, ...args], { encoding: "utf8" });

test("each kind's files are tools/paths.py's, by the same names in the same order", () => {
  const want: Record<string, [string, string][]> = JSON.parse(python("each"));
  assert.ok(Object.keys(want).length > 0);
  for (const [kind, files] of Object.entries(want)) {
    const got = [...each(kind)].map(([name, url]): [string, string] => [name, rel(url)]);
    assert.deepEqual(got, files, kind);
  }
});

test("a fixture by its key is where tools/paths.py puts it, a group's too", () => {
  for (const [dir, name] of [["tiff", "bilevel.tif"], ["dicom_series", "a/b"]]) {
    const at = python("fixtures", dir).trim();
    assert.equal(rel(fixture(`${dir}/${name}`)), `${at}/${name}`);
  }
});

test("a URL outside the root has no path relative to it", () => {
  assert.throws(() => rel(new URL("../outside", ROOT)), /is not inside the repository's root/);
});
