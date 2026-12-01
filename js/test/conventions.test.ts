// A convention's URLs at a version from 1 (js/src/zarrify/common.ts `convention`) name the
// format's files where tools/paths.json's templates `schema` and `spec` put them, at the version's
// tag, as the Rust core's (rust/refkv-core/src/out.rs `convention_urls`) and tools/profiles.py's
// `cmo` do: each one's test checks the same, so that the three agree before a version is raised.

import assert from "node:assert/strict";
import { relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { path, ROOT } from "../src/paths_node.ts";
import { convention, PROFILES } from "../src/zarrify/common.ts";
import type { Profile } from "../src/zarrify/profiles.ts";

test("a tagged convention names its files where the templates put them", () => {
  const root = fileURLToPath(ROOT);
  const at = (kind: string, p: string): string => relative(root, fileURLToPath(path(kind, p)));
  const names = Object.keys(PROFILES) as Profile[];
  assert.ok(names.length > 0);
  for (const p of names) {
    const tag = `zarrify-${p}-v3`;
    const cmo = convention(p, 3);
    assert.equal(cmo.schema_url, `https://raw.githubusercontent.com/d-v-b/refkv/refs/tags/${tag}/${at("schema", p)}`);
    assert.equal(cmo.spec_url, `https://github.com/d-v-b/refkv/blob/${tag}/${at("spec", p)}`);
  }
});
