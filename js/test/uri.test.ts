// Strict RFC 3986 references (uri.ts), which the Rust core (rust/refkv-uri) gives from its own
// small wasm32 module (rust/refkv-uri-wasm), as it gives them to the Python host
// (python/src/refkv/uri.py).

import assert from "node:assert/strict";
import { test } from "node:test";

import { isUriReference, resolveReference } from "../src/uri.ts";

test("isUriReference and resolveReference take any string, a newline in it too", () => {
  for (const [ref, ok] of [
    ["a/b?q#f", true],
    ["//[::1]:8000/x", true],
    ["#a\nb", false],
    ["?a\nb", false],
    ["//h\n", false],
    ["//[hello]", false],
    ["a\n", false],
  ] as const) {
    assert.equal(isUriReference(ref), ok, JSON.stringify(ref));
  }
  assert.equal(resolveReference("http://h/#a\nb", "x"), "http://h/x");
  assert.equal(resolveReference("http://a/b/c/d;p?q", "../g"), "http://a/b/g");
  assert.equal(resolveReference("x:/bar/baz/", "%2E%2E/y"), "x:/bar/y");
  assert.equal(resolveReference("foo:/", ".//b"), "foo:/.//b");
});

test("resolveReference throws for a string that is not a reference", () => {
  assert.throws(() => resolveReference("http://h/", "#a\nb"), /not a valid URI reference/);
});

test("resolveReference throws for a base that is no URI", () => {
  assert.throws(() => resolveReference("http://h/?a\nb", ""), /not a valid base URI/);
});
