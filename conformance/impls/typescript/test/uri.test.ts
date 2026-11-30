// Resolution under revision 12 (spec §5
// <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table>): a dot segment written
// with %2E is removed, and a path that would start with // with no authority gets /. before it.

import assert from "node:assert/strict";
import { test } from "node:test";

import { fileUriToPath, parseUriReference, recompose, resolve } from "../src/uri.ts";

test("resolve removes encoded dot segments and writes /. before //", () => {
  for (const [base, r, want] of [
    ["http://a/b/c/d", "%2E%2E/g", "http://a/b/g"],
    ["http://a/b/c/d", "%2e/g", "http://a/b/c/g"],
    ["http://a/b/c/d", ".%2E/g", "http://a/b/g"],
    ["http://a/b/c/d", "%2E./g/%2e", "http://a/b/g/"],
    ["http://a/b/c/d", "a%2Eb/%2E%2Ex/g", "http://a/b/c/a%2Eb/%2E%2Ex/g"],
    ["http://a/b/c/d", "http://x/%2E%2E/y", "http://x/y"],
    ["http://a/b/c/d", "//x/p/%2e%2E/q", "http://x/q"],
    ["http://a/b/c/d", "g?%2E%2E#%2E", "http://a/b/c/g?%2E%2E#%2E"],
    ["foo:/", ".//b", "foo:/.//b"],
    ["foo:/a/b", "..//c", "foo:/.//c"],
    ["http://a/b", "foo:/.//b", "foo:/.//b"],
    ["http://a/b", "foo:a/..//b", "foo:/.//b"],
    ["foo://h/a", ".//b", "foo://h//b"],
    ["HTTP://A/b%41/c", "d?Q#F", "HTTP://A/b%41/d?Q#F"],
    ["http://a/b#f", "c", "http://a/c"],
    ["http://a/b/c/d;p?q", "../../../g", "http://a/g"],
    ["http://a/b/c", "%2E%2E%2E/%252E/x", "http://a/b/%2E%2E%2E/%252E/x"],
  ]) {
    const got = recompose(resolve(parseUriReference(base)!, parseUriReference(r)!));
    assert.equal(got, want, JSON.stringify([base, r]));
  }
});

test("a file: path written with /. before // is refused by the file: mapping", () => {
  const t = resolve(parseUriReference("file:///d/arch.vzip")!, parseUriReference("file:/a/..//x")!);
  assert.equal(recompose(t), "file:/.//x");
  assert.match(String(fileUriToPath(t)), /dot segment/);
});
