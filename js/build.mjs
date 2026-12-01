// Builds dist/: the service worker (vzip-sw.js, a classic script so it works
// in every browser with service workers), the embeddable zarrifier
// (refkv_embed.js, an ES module: src/embed.ts), the demo page, the map page for
// Sentinel-2 products (map.html, with OpenLayers, and the JPEG 2000 decoder
// and its worker), and the Rust core's wasm32 build (refkv_core.wasm, which
// `#irwasm` fetches from beside the script; `just js::wasm` builds it). refkv-uri's
// module (refkv_uri.wasm, built with it) is inlined into each bundle as `#uriwasm`.
//
// The JPEG 2000, JPEG XR and HEVC decoders (jpeg2000_decoder.wasm: hayro-jpeg2000,
// Apache-2.0 OR MIT; jpegxr.wasm: jxrlib, BSD-2-Clause; libde265.wasm: libde265,
// LGPL-3.0) are the Neuroglancer fork's (https://github.com/d-v-b/neuroglancer,
// branch vzip, src/sliceview/jpeg2000/, src/sliceview/jpegxr/ and src/sliceview/hevc/), read from
// $NEUROGLANCER, by default a clone next to this repository (../neuroglancer),
// as serve.mjs and pages.sh read the fork. Without them the map page cannot
// decode bands, and the demo cannot sample contrast from such chunks.
//
// REFKV_FORMAT=phkv builds the phkv variant of the demo into dist-phkv/: the same page and worker,
// but the worker writes the archives it zarrifies as standalone phkv stores
// (spec/bindings/phkv.md) rather than vzip archives, and the page's text says so. The default,
// `vzip`, builds dist/.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import * as esbuild from "esbuild";
import * as paths from "./src/paths_node.ts";

const here = path.dirname(fileURLToPath(import.meta.url));
// The repository's other areas, from tools/paths.json (src/paths_node.ts)
const target = (rel) => fileURLToPath(paths.shared("target", rel));
const demo = (rel) => fileURLToPath(paths.shared("demo", rel));

const format = process.env.REFKV_FORMAT ?? "vzip";
if (format !== "vzip" && format !== "phkv") {
  console.error(`REFKV_FORMAT=${format}: expected vzip or phkv`);
  process.exit(1);
}
const dist = path.join(here, format === "vzip" ? "dist" : `dist-${format}`);
const wasm = process.env.REFKV_CORE_WASM || target("web/refkv_core.wasm");
if (!fs.existsSync(wasm)) {
  console.error(`${wasm} is missing: build it with \`just js::wasm\``);
  process.exit(1);
}
const uriWasm = process.env.REFKV_URI_WASM || target("web/refkv_uri.wasm");
if (!fs.existsSync(uriWasm)) {
  console.error(`${uriWasm} is missing: build it with \`just js::wasm\``);
  process.exit(1);
}
const neuroglancer = process.env.NEUROGLANCER ?? path.join(here, "../../neuroglancer");
const decoders = [
  path.join(neuroglancer, "src/sliceview/jpeg2000/jpeg2000_decoder.wasm"),
  path.join(neuroglancer, "src/sliceview/jpegxr/jpegxr.wasm"),
  path.join(neuroglancer, "src/sliceview/hevc/libde265.wasm"),
];
fs.rmSync(dist, { recursive: true, force: true });
// The profile registry, each format's profile.json, inlined as `#profiles`
// (src/zarrify/profiles_bundled.ts)
const registry = paths.names().map((p) => JSON.parse(fs.readFileSync(paths.path("profile", p), "utf8")))
  .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
// The earliest refkv release the demo's Python script needs: the latest release tag of this
// commit (python/RELEASING.md), as a PEP 440 version, or none in a checkout without tags
let release = "";
try {
  const tag = execFileSync("git", ["describe", "--tags", "--match", "v*", "--abbrev=0"], { cwd: here, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  release = tag.replace(/^v/, "").replace(/-rc\.(\d+)$/, "rc$1");
} catch {
  console.warn("no release tag: the demo's Python script names no refkv version");
}
// The service worker's build, which names the cache of the archives it saves (src/sw.ts), so that
// a deploy starts it clean: this commit, and the build's time if the checkout has uncommitted
// changes or is not a checkout
let workerBuild = `t${Date.now()}`;
try {
  const git = (...args) => execFileSync("git", args, { cwd: here, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  workerBuild = git("rev-parse", "HEAD") + (git("status", "--porcelain") === "" ? "" : `-${workerBuild}`);
} catch {
  console.warn("not a git checkout: the service worker's saved archives are named for the build's time");
}
// ../demo is outside this package: its imports resolve to this package's node_modules
const common = {
  bundle: true, target: "es2022", sourcemap: true, logLevel: "info", nodePaths: [path.join(here, "node_modules")],
  define: {
    __REFKV_PROFILES__: JSON.stringify(registry),
    __REFKV_RELEASE__: JSON.stringify(release),
    __REFKV_BUILD__: JSON.stringify(workerBuild),
    __REFKV_FORMAT__: JSON.stringify(format),
    __REFKV_URI_WASM__: JSON.stringify(fs.readFileSync(uriWasm).toString("base64")),
  },
};
const build = (entry, outfile, options = {}) =>
  esbuild.build({ ...common, entryPoints: [path.resolve(here, entry)], outfile: path.join(dist, outfile), ...options });
await build("src/sw.ts", "vzip-sw.js", { format: "iife" });
await build(demo("demo.ts"), "demo.js", { format: "esm" });
// The zarrifier for a host that reads the input itself (src/embed.ts): the Neuroglancer fork
// vendors it, with the core's wasm32 module, for its `refkv:` kvstore (src/third_party/refkv/).
// The module is refkv_core.wasm since the crate's rename (refkv_ir.wasm before it): a fork that
// vendors this build loads it by that name
await build("src/embed.ts", "refkv_embed.js", { format: "esm", sourcemap: false });
// zarrita imports its blosc, lz4 and zstd codecs (numcodecs, 1.4 MB with their
// wasm inline) dynamically: split them out, to be loaded only when an array
// uses them.
await esbuild.build({
  ...common, entryPoints: { map: demo("map/map.ts") }, outdir: dist,
  format: "esm", minify: true, splitting: true, chunkNames: "map-chunks/[name]-[hash]",
});
await build(demo("map/jpeg2k_worker.ts"), "jpeg2k_worker.js", { format: "iife", minify: true });
// The demo page, its profile blocks filled from the registry and each profile's demo examples
// (tools/paths.json's `demo`: so that adding a format edits no shared file): the formats
// sentence, the examples, and their credits
const prose = (items) => (items.length === 1 ? items[0] : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`);
const formats = registry.filter((e) => e.kind !== "layout");
const sources = (kind) => formats.filter((e) => e.kind === kind).map((e) => e.source);
const both = sources("both");
const examples = [];
const credits = [];
for (const e of registry) {
  const file = fileURLToPath(paths.path("demo", e.name));
  if (!fs.existsSync(file)) continue;
  const text = fs.readFileSync(file, "utf8");
  const credit = text.match(/^<!-- credit: ([\s\S]*?) -->$/m);
  if (credit) credits.push(`${e.title}: ${credit[1]}`);
  for (const line of text.split("\n")) {
    if (line.trim() && !line.startsWith("<!-- credit:")) examples.push(line.startsWith("    ") ? line : `    ${line}`);
  }
}
const blocks = {
  "demo-lede": `${prose(sources("file"))} files, ${prose(sources("store"))} stores${both.length ? `, and ${prose(both)} products` : ""} are supported;`,
  "demo-examples": examples.join("\n").trimStart(),
  "demo-credits": `${credits.join("; ")}.`,
};
let page = fs.readFileSync(demo("index.html"), "utf8");
for (const [name, text] of Object.entries(blocks)) {
  const marker = new RegExp(`<!-- profiles:${name} -->[\\s\\S]*?<!-- /profiles -->`);
  if (!marker.test(page)) throw new Error(`demo/index.html has no block ${name}`);
  page = page.replace(marker, () => text);
}
if (format === "phkv") page = phkvPage(page);
fs.writeFileSync(path.join(dist, "index.html"), page);
fs.copyFileSync(demo("map/map.html"), path.join(dist, "map.html"));
fs.copyFileSync(wasm, path.join(dist, "refkv_core.wasm"));
for (const decoder of decoders) {
  if (fs.existsSync(decoder)) {
    fs.copyFileSync(decoder, path.join(dist, path.basename(decoder)));
  } else {
    console.warn(`${decoder} is missing: the pages will not decode its codec (set NEUROGLANCER)`);
  }
}

/**
 * The demo page for the phkv variant: its text names a phkv store where the page says vzip archive,
 * and says what a phkv store can and cannot do today. Every substitution must match, so that a
 * change to demo/index.html that the variant would miss fails the build.
 */
function phkvPage(html) {
  const sub = (re, to) => {
    if (!re.test(html)) throw new Error(`demo/index.html has no ${re}: update phkvPage in js/build.mjs`);
    html = html.replace(re, () => to);
  };
  sub(/<title>Image files to Zarr in the browser<\/title>/, "<title>Image files to Zarr in the browser (phkv)</title>");
  sub(
    /into a vzip archive in the browser and serves it as plain Zarr, opened here in Neuroglancer or on a map\. Host the archive, and its Neuroglancer link opens anywhere\./,
    "into a phkv store in the browser and serves it as plain Zarr, opened here in Neuroglancer or on a map. " +
      "The phkv variant of the refkv demo: one file, whose keys a perfect hash finds in one hop.",
  );
  sub(/<h1>Image files to Zarr in the browser<\/h1>/, "<h1>Image files to Zarr in the browser, with phkv</h1>");
  sub(/or a \.vzip archive\. Your browser/, "a .vzip archive or a .phkv store. Your browser");
  sub(/or a \.vzip archive">/, "a .vzip archive or a .phkv store\">");
  sub(/Download \.vzip/, "Download .phkv");
  sub(
    /<p class="share" id="share-local">[\s\S]*?<\/p>/,
    `<p class="share" id="share-local">This Neuroglancer link opens only on this site, in a browser where this page
      has zarrified the file: the page's service worker answers its reads. The store it keeps is a
      <a href="https://github.com/d-v-b/refkv/blob/main/spec/bindings/phkv.md">phkv</a> store (a draft
      format): download the .phkv and open its URL here, from a server that allows cross-origin reads (CORS), or read
      it with refkv's Rust crate. The Neuroglancer fork and refkv's Python package read vzip archives, not phkv stores
      yet, so there is no link to share. The store refers to the original's bytes by URL, so it stays small, and pins
      each source's size.</p>`,
  );
  sub(/writes a vzip archive in memory/, "writes a phkv store in memory");
  sub(
    /That link works only\s+here; download the archive and host it, and the Neuroglancer link to its URL opens in any deployment\s+of the viewer, with no service worker\./,
    "That link works only here. A phkv store is one file, indexed by a perfect hash, so a reader finds a key in " +
      "one hop, however many keys it has; this page can open one you host (a .phkv URL).",
  );
  return html;
}
