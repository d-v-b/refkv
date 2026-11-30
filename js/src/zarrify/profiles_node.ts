// `#profiles` in Node (package.json "imports"): the registry's entries, formats/<name>/profile.json
// at the repository's root, by name.

import { existsSync, readdirSync, readFileSync } from "node:fs";
import type { ProfileEntry } from "./profiles.ts";

const dir = new URL("../../../formats/", import.meta.url);

export const REGISTRY: ProfileEntry[] = readdirSync(dir)
  .map((d) => new URL(`${d}/profile.json`, dir))
  .filter((f) => existsSync(f))
  .map((f) => JSON.parse(readFileSync(f, "utf8")) as ProfileEntry)
  .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
