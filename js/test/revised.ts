// The fixtures whose layout or verdict their profile changed after the freeze, which the frozen
// reference does not give (conformance/zarrify/revised/README.md): each format's list, where it
// has one.

import fs from "node:fs";
import { names, path } from "../src/paths_node.ts";

export const REVISED = new Set<string>(names().map((p) => path("revised", p)).filter((f) => fs.existsSync(f))
  .flatMap((f) => fs.readFileSync(f, "utf8").split("\n"))
  .filter((line) => line && !line.startsWith("#")));
