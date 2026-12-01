// `#profiles` in Node (package.json "imports"): the registry's entries, each format's profile.json
// (tools/paths.json), by name.

import { readFileSync } from "node:fs";
import { names, path } from "../paths_node.ts";
import type { ProfileEntry } from "./profiles.ts";

export const REGISTRY: ProfileEntry[] = names()
  .map((p) => JSON.parse(readFileSync(path("profile", p), "utf8")) as ProfileEntry)
  .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
