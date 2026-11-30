// Where the repository keeps each kind of file, for Node code (the build, the tests, the registry's
// `#profiles`): tools/paths.json, which `just profiles` writes from tools/paths.py, the one place a
// tool learns a path outside its own directory. Node-only: no browser bundle may import it.
//
// Each path is a file: URL. A directory's ends in "/", so that `new URL(name, dir)` resolves inside
// it; a path that does not exist is taken for a file.

import fs from "node:fs";

/** The repository's root. */
export const ROOT = new URL("../../", import.meta.url);

interface PathsJson {
  /** A location every format shares, by name, relative to the root. */
  shared: Record<string, string>;
  /** Each kind of a format's file, relative to the root: `{p}` its name, `{m}` its module name. */
  templates: Record<string, string>;
}

const PATHS: PathsJson = JSON.parse(fs.readFileSync(new URL("tools/paths.json", ROOT), "utf8"));

/** The URL of `rel`, relative to the root, ending in "/" when it is a directory. */
function at(rel: string): URL {
  const url = new URL(rel, ROOT);
  return fs.statSync(url, { throwIfNoEntry: false })?.isDirectory() ? new URL(`${rel}/`, ROOT) : url;
}

/** The shared location `name` (a key of paths.json's `shared`, such as "fixtures" or "target"), or
 * the path `sub` inside it. */
export function shared(name: string, ...sub: string[]): URL {
  const rel = PATHS.shared[name];
  if (rel === undefined) throw new Error(`tools/paths.json names no shared location ${name}`);
  return at([rel, ...sub].join("/"));
}

/** The path of `kind` (a key of paths.json's `templates`) for the format `p`, or the path `sub`
 * inside it. */
export function path(kind: string, p: string, ...sub: string[]): URL {
  const template = PATHS.templates[kind];
  if (template === undefined) throw new Error(`tools/paths.json names no kind ${kind}`);
  return at([template.replaceAll("{p}", p).replaceAll("{m}", p.replaceAll("-", "_")), ...sub].join("/"));
}

/** The files of the format `p`, by kind: `of("tiff").demo`. */
export function of(p: string): Record<string, URL> {
  return Object.fromEntries(Object.keys(PATHS.templates).map((kind) => [kind, path(kind, p)]));
}

/** Every format's name, from the registry's directories, sorted. */
export function names(): string[] {
  return fs.readdirSync(shared("formats")).filter((p) => fs.existsSync(path("profile", p))).sort();
}

/** The fixture directory `dir`: a format's name, or a group of its inputs (`dicom_series`). */
export function fixtures(dir: string): URL {
  const url = path("fixtures", dir);
  return url.href.endsWith("/") ? url : new URL(`${url.href}/`);
}

/** The fixture `key`, `<directory>/<name>` as the manifests and test tables name one (a store's key
 * may end in "/"). */
export function fixture(key: string): URL {
  const slash = key.indexOf("/");
  if (slash < 0) return fixtures(key);
  const rest = key.slice(slash + 1);
  return rest === "" ? fixtures(key.slice(0, slash)) : new URL(rest, fixtures(key.slice(0, slash)));
}
