// The profile registry, formats/<name>/profile.json (one file per profile), as `#profiles`
// gives it: read from the repository in Node (profiles_node.ts) and inlined into the bundles by
// build.mjs (profiles_bundled.ts), so that adding a profile adds its file and edits nothing here.

import { REGISTRY as ENTRIES } from "#profiles";

/** A profile's or dataset layout's name: a registry entry's `name`. */
export type Profile = string;

/** A registry entry (tools/profiles.py documents its members). */
export interface ProfileEntry {
  name: Profile;
  title: string;
  uuid: string;
  version: number;
  kind: "file" | "store" | "both" | "layout";
  /** The profile's store run in the core, or null: a store a listing finds, or a file read with the
   * files beside it, always or on demand (tools/profiles.py). */
  store_run:
    | {
        form: "listed";
        /** The keys that choose the profile for a store (spec/zarrify.md §1.4
         * <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>): its
         * precedence (lower first), and keys at the root any one of which chooses it, or a suffix
         * a key at any depth chooses it by. */
        root_keys: { precedence: number } & ({ names: string[] } | { suffix: string });
      }
    | { form: "always" | "on_demand"; named: string; section: string; case?: true }
    | null;
  /** Where the file profile's signature or detector is tested among the others (lower first; ties
   * by name), or null for one with neither. */
  sniff: number | null;
  /** The container whose parser reads the profile, a refinement of it (TIFF, for NDPI and QPTIFF),
   * which also chooses it when no signature, detector or root keys do (the HDF5 profile's chooses
   * IMS and H5J, the Zarr v2 profile's OME-Zarr), or null. */
  chosen_by: Profile | null;
  /** The coded streams the profile's arrays hold, which the refkv.stream codec decodes: audio for a
   * profile of audio streams alone, video for one whose streams include video; or null. */
  media: "audio" | "video" | null;
  suffixes: string[];
  reference: number | null;
  source: string;
  inputs: string;
  for: string;
}

/** The registry's entries, by name. */
export const REGISTRY: readonly ProfileEntry[] = ENTRIES;

/** The file profiles' names (kind "file" or "both"): the formats of the core's file runs. */
export const FILE_FORMATS: ReadonlySet<Profile> = new Set(
  REGISTRY.filter((e) => e.kind === "file" || e.kind === "both").map((e) => e.name),
);
