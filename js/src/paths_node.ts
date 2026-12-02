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
  /** The fixture directories that are a group of a format's inputs, by name: [its format, its name
   * in its format's home]. */
  groups: Record<string, [string, string]>;
  /** Where a group's file of a kind is, for the kinds whose group's file is not the template's
   * with the group's name for `{p}`: `{p}` and `{m}` its format's, `{g}` its name in its home. */
  group_templates: Record<string, string>;
}

const PATHS: PathsJson = JSON.parse(fs.readFileSync(new URL("tools/paths.json", ROOT), "utf8"));

/** The URL of `rel`, relative to the root, ending in "/" when it is a directory. */
function at(rel: string): URL {
  const url = new URL(rel, ROOT);
  return fs.statSync(url, { throwIfNoEntry: false })?.isDirectory() ? new URL(`${rel}/`, ROOT) : url;
}

/** The path of `url`, a file: URL inside the root, relative to the root and "/"-separated on every
 * platform, without a directory's trailing "/": the name tools/paths.py gives it
 * (`path.relative_to(ROOT).as_posix()`). `node:path`'s `relative` would give "\\" on Windows. */
export function rel(url: URL): string {
  if (url.protocol !== ROOT.protocol || !url.pathname.startsWith(ROOT.pathname)) {
    throw new Error(`${url.href} is not inside the repository's root ${ROOT.href}`);
  }
  return decodeURIComponent(url.pathname.slice(ROOT.pathname.length)).replace(/\/$/, "");
}

/** The shared location `name` (a key of paths.json's `shared`, such as "phkv_fixtures" or "target"), or
 * the path `sub` inside it. */
export function shared(name: string, ...sub: string[]): URL {
  const rel = PATHS.shared[name];
  if (rel === undefined) throw new Error(`tools/paths.json names no shared location ${name}`);
  return at([rel, ...sub].join("/"));
}

/** The path of `kind` (a key of paths.json's `templates`) for the format `p` (or the fixture
 * directory `p`, a group's name of paths.json's `groups`), relative to the root, as tools/paths.py's
 * `template`. */
function template(kind: string, p: string): string {
  const t = PATHS.templates[kind];
  if (t === undefined) throw new Error(`tools/paths.json names no kind ${kind}`);
  const group = PATHS.groups[p];
  const grouped = PATHS.group_templates[kind];
  if (group !== undefined && grouped !== undefined) {
    const [f, g] = group;
    return grouped.replaceAll("{p}", f).replaceAll("{m}", f.replaceAll("-", "_")).replaceAll("{g}", g);
  }
  return t.replaceAll("{p}", p).replaceAll("{m}", p.replaceAll("-", "_"));
}

/** The path of `kind` (a key of paths.json's `templates`) for the format `p` (or the fixture
 * directory `p`), or the path `sub` inside it. */
export function path(kind: string, p: string, ...sub: string[]): URL {
  return at([template(kind, p), ...sub].join("/"));
}

/** The files of the format `p`, by kind: `of("tiff").demo`. */
export function of(p: string): Record<string, URL> {
  return Object.fromEntries(Object.keys(PATHS.templates).map((kind) => [kind, path(kind, p)]));
}

/** Every format's name, from the registry's directories, sorted. */
export function names(): string[] {
  return fs.readdirSync(shared("formats")).filter((p) => fs.existsSync(path("profile", p))).sort();
}

/** Every file or directory of `kind` that exists, by the name its path gives, in the order of the
 * paths: every match of the template, a format's or not, and each group's, as tools/paths.py's
 * `each`. */
export function each(kind: string): Map<string, URL> {
  const pattern = PATHS.templates[kind];
  if (pattern === undefined) throw new Error(`tools/paths.json names no kind ${kind}`);
  const modules = new Map(names().map((p) => [p.replaceAll("-", "_"), p]));
  let found: [string, string][] = [["", ""]];
  for (const segment of pattern.split("/")) {
    const slot = segment.includes("{p}") ? "{p}" : segment.includes("{m}") ? "{m}" : null;
    if (slot === null) {
      found = found.map(([name, rel]) => [name, rel ? `${rel}/${segment}` : segment]);
      continue;
    }
    const [head, tail] = segment.split(slot);
    found = found.flatMap(([, rel]) => {
      const dir = new URL(rel ? `${rel}/` : "./", ROOT);
      if (!fs.existsSync(dir)) return [];
      return fs.readdirSync(dir).sort()
        .filter((f) => f.length > head.length + tail.length && f.startsWith(head) && f.endsWith(tail))
        .map((f): [string, string] => {
          const name = f.slice(head.length, f.length - tail.length);
          return [slot === "{m}" ? (modules.get(name) ?? name) : name, rel ? `${rel}/${f}` : f];
        });
    });
  }
  const named = new Map(found.filter(([, rel]) => fs.existsSync(new URL(rel, ROOT))));
  for (const g of Object.keys(PATHS.groups)) {
    const rel = template(kind, g);
    if (fs.existsSync(new URL(rel, ROOT))) named.set(g, rel);
  }
  return new Map([...named].sort(([, a], [, b]) => byComponents(a, b)).map(([name, rel]) => [name, at(rel)]));
}

/** The order of two relative paths, component by component, as Python orders its `Path`s. */
function byComponents(a: string, b: string): number {
  const [x, y] = [a.split("/"), b.split("/")];
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  }
  return x.length - y.length;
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
