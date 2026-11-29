"""Each tagged convention's version follows its output (spec/zarrify.md, Profiles, **Conventions
and versions** <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#profiles>): a convention at
a version `N` of 1 or more, once tagged `zarrify-<p>-vN`, gives every input of the corpus the output
the tag's manifest records, or its version is raised.

    uv run python spec/tools/versions.py check   # exit 1 on an output changed under an unraised version
    uv run python spec/tools/versions.py tags    # the tags the registry asks for, one a line

A convention's output is what spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence> compares: its
entries (the manifests' `entries`, `layout` and `source` digests), its source table (`sources`),
the profile it declares, and whether the input is rejected, with the rejection's message. The
order of the entries, their placement and the summary are the writer's, so they are not compared.
The manifests (conformance/outputs/manifests/, written by conformance/outputs/digest.py) hold
those digests for each input, so the check builds nothing: it reads the manifests at the tag and
in the working tree. An input counts for the convention its output declares at either revision,
or, rejected at both, for its fixture directory's. Inputs that only one manifest holds are new or
gone, and change no convention. Version 0 is a draft, which promises nothing, and is never
tagged; a version whose tag does not exist yet is new, and has promised nothing either.

`tags` lists `zarrify-<p>-v<N>` for each profile of the registry (spec/zarrify/profiles/) at a
version of 1 or more, from the registry's JSON alone, so that a workflow tags a merge without
building the package (.github/workflows/tag-conventions.yml).
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
PROFILES = ROOT / "spec" / "zarrify" / "profiles"
MANIFESTS = "conformance/outputs/manifests"
# the members of a manifest's result that are the output (spec/zarrify.md §1.1); the others are
# the writer's
OUTPUT = ("profile", "entries", "layout", "source", "sources", "error", "message")
MODES = ("plain", "checksums")

type Record = dict[str, Any]


def registry() -> dict[str, int]:
    """Each profile's version, from the registry's JSON."""
    return {str(e["name"]): int(e["version"])
            for e in (json.loads(p.read_text(encoding="utf-8")) for p in sorted(PROFILES.glob("*.json")))}


def tag(profile: str, version: int) -> str:
    return f"zarrify-{profile}-v{version}"


def records(texts: list[str]) -> dict[str, Record]:
    """The records of manifest files' texts, by input."""
    return {r["input"]: r for t in texts for r in map(json.loads, t.splitlines())}


def expanded(rec: Record, mode: str) -> dict[str, Any]:
    """A record's result for `mode`, whole (a record's `checksums` holds only what differs from
    `plain`, or is `"plain"`)."""
    plain, value = rec["plain"], rec[mode]
    if value == "plain":
        return plain
    if "error" in plain or "error" in value:
        return value
    return {**plain, **value}


def output(rec: Record) -> dict[str, dict[str, Any]]:
    """The parts of a record that are the output, in both modes."""
    return {m: {k: v for k, v in expanded(rec, m).items() if k in OUTPUT} for m in MODES}


def owners(name: str, *recs: Record) -> set[str]:
    """The profiles an input's outputs declare, or, when every one is a rejection, its fixture
    directory's."""
    declared = {str(r["plain"]["profile"]) for r in recs if r["plain"].get("profile")}
    return declared or {name.split("/", 1)[0]}


def changed(base: Mapping[str, Record], head: Mapping[str, Record]) -> dict[str, list[str]]:
    """The inputs both manifests hold whose outputs differ, by each profile they count for."""
    out: dict[str, list[str]] = {}
    for name in sorted(base.keys() & head.keys()):
        a, b = base[name], head[name]
        if output(a) != output(b):
            for p in sorted(owners(name, a, b)):
                out.setdefault(p, []).append(name)
    return out


def problems(versions: Mapping[str, int], tagged: Callable[[str], bool],
             manifest_at: Callable[[str], Mapping[str, Record]], head: Mapping[str, Record]) -> list[str]:
    """Each tagged convention whose output changed since its tag under the same version: `versions`
    the registry's, `tagged(tag)` whether a tag exists, `manifest_at(tag)` the manifest's records
    at a tag, `head` the working tree's."""
    out = []
    for p, version in sorted(versions.items()):
        t = tag(p, version)
        if version == 0 or not tagged(t):
            continue
        names = changed(manifest_at(t), head).get(p, [])
        if names:
            shown = ", ".join(names[:5]) + (f" and {len(names) - 5} more" if len(names) > 5 else "")
            out.append(f"{p}: its output changed since {t} ({shown}), and its version is still {version}: "
                       f"raise it in spec/zarrify/profiles/{p}.json and record the change in "
                       f"spec/zarrify/changes/{p}/")
    return out


def _git(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=False)


def _tagged(t: str) -> bool:
    return _git("rev-parse", "-q", "--verify", f"refs/tags/{t}").returncode == 0


def _manifest_at(rev: str) -> dict[str, Record]:
    names = _git("ls-tree", "--name-only", f"{rev}:{MANIFESTS}").stdout.split()
    return records([_git("show", f"{rev}:{MANIFESTS}/{n}").stdout for n in names if n.endswith(".jsonl")])


def _head() -> dict[str, Record]:
    return records([p.read_text(encoding="utf-8") for p in sorted((ROOT / MANIFESTS).glob("*.jsonl"))])


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("command", choices=["check", "tags"])
    args = ap.parse_args()
    if args.command == "tags":
        for p, version in registry().items():
            if version >= 1:
                print(tag(p, version))
        return 0
    found = problems(registry(), _tagged, _manifest_at, _head())
    for m in found:
        print(m, file=sys.stderr)
    if not found:
        print("versions: every tagged convention gives its tag's outputs, or its version was raised")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
