"""Each tagged convention's version follows its output (spec/zarrify.md, Profiles, **Conventions
and versions** <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#profiles>): a convention at
a version `N` of 1 or more, once tagged `zarrify-<p>-vN`, gives every input of the corpus the output
the tag's manifest records, or its version is raised.

    uv run python tools/versions.py check        # exit 1 on an output changed under an unraised version
    uv run python tools/versions.py tag [--push]  # make (and push) the tags the registry asks for

A convention's output is what spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence> compares: its
entries (the manifests' `entries`, `layout` and `source` digests), its source table (`sources`),
the profile it declares, and whether the input is rejected (or fails, which is not a rejection),
by the exception's name. A rejection's message, the order of the entries, their placement and the
summary are not the output, so they are not compared. The
manifests (each fixture directory's, at tools/paths.py's `manifest`, written by tools/digest.py)
hold those digests for each input, so the check builds nothing: it reads the manifests at the tag and in the
working tree. An input counts for the convention its output declares at either revision, or,
refused at both, for its fixture directory's. Inputs that only one manifest holds are new or gone,
and change no convention. Version 0 is a draft, which promises nothing, and is never tagged; a
version whose tag does not exist yet is new, and has promised nothing either. A tag whose tree
holds no manifest fails the check, rather than compare nothing; a tagged convention that no input
of the tag's manifest declares (a dataset layout's) is reported, since nothing checks it.

The digests are of bytes, so the check is stricter than spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence> in one respect: a
`zarr.json` written with its members in another order, or other whitespace, is equivalent under that
section but changes the `layout` digest. The core writes JSON one way, so only a change to that writer does this; such a
change to a tagged convention needs the digest made canonical first, not a version raised.

`tag` makes `zarrify-<p>-v<N>` for each profile of the registry (formats/*/profile.json) at a
version of 1 or more that has no tag yet, from the registry's JSON alone, so that a workflow tags a
merge without building the package (.github/workflows/tag-conventions.yml). A tag is made at the
commit that set the version: in HEAD's first-parent history of the profile's registry file, the
oldest commit of the latest run of commits whose file has that version, whichever run makes it, so
that a run that is skipped or late tags the same commit. A shallow clone, whose history is cut,
is refused. A tag that exists is kept: a version's files never change. With `--push`, a tag counts
as existing only once origin has it, so a run whose push failed pushes it when run again.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Iterable, Mapping
from pathlib import Path
from typing import Any

import paths
import profiles

ROOT = paths.ROOT
MANIFESTS = paths.TEMPLATES["manifest"].replace("{p}", "<dir>")  # where a fixture directory's manifest is
# the members of a manifest's result that are the output (spec/zarrify.md §1.1
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>); the others are the writer's
OUTPUT = ("profile", "entries", "layout", "source", "sources", "error")
MODES = ("plain", "checksums")

type Record = dict[str, Any]


def registry() -> dict[str, int]:
    """Each profile's version, from the registry (`profiles.load`, which refuses an empty one)."""
    return {str(e["name"]): int(e["version"]) for e in profiles.load()}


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
    """The parts of a record that are the output, in both modes: a refused input's is its
    exception's name, whatever its message."""
    out = {}
    for m in MODES:
        result = expanded(rec, m)
        out[m] = ({"error": result["error"]} if "error" in result
                  else {k: v for k, v in result.items() if k in OUTPUT})
    return out


def owners(name: str, *recs: Record) -> set[str]:
    """The profiles an input's outputs declare, in either mode, or, when every one is refused, its
    fixture directory's (a directory that is not a profile's counts for none)."""
    declared = {str(p) for r in recs for m in MODES if (p := expanded(r, m).get("profile"))}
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


def unchecked(versions: Mapping[str, int], tagged: Callable[[str], bool],
              manifest_at: Callable[[str], Mapping[str, Record]]) -> list[str]:
    """Each tagged convention that no input of its tag's manifest declares, which the check
    cannot see."""
    out = []
    for p, version in sorted(versions.items()):
        t = tag(p, version)
        if version and tagged(t) and not any(p in owners(n, r) for n, r in manifest_at(t).items()):
            out.append(f"{p}: no input of {t}'s manifests declares it, so its outputs are not checked")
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
        base = manifest_at(t)
        if not base:
            out.append(f"{p}: {t} holds no manifest at {MANIFESTS}, so its outputs cannot be compared")
            continue
        names = changed(base, head).get(p, [])
        if names:
            shown = ", ".join(names[:5]) + (f" and {len(names) - 5} more" if len(names) > 5 else "")
            out.append(f"{p}: its output changed since {t} ({shown}), and its version is still {version}: "
                       f"raise it in {paths.template('profile', p)} and record the change in "
                       f"{paths.template('changes', p)}/")
    return out


def _git(*args: str, root: Path = ROOT) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["git", *args], cwd=root, capture_output=True, text=True, check=False)


def _tagged(t: str, root: Path = ROOT) -> bool:
    return _git("rev-parse", "-q", "--verify", f"refs/tags/{t}", root=root).returncode == 0


def _manifest_at(rev: str, root: Path = ROOT) -> dict[str, Record]:
    """The records of every manifest in the tree of `rev`: each file there that is a manifest by
    today's templates (`paths.matches`). Every tag of a convention has that layout, since none was
    made before the manifests moved to their formats' homes. A later move of them must teach this
    the layout each tag has, or a tag's manifests at the old place are missed."""
    listed = _git("ls-tree", "-r", "--name-only", "-z", rev, root=root).stdout.split("\0")
    return records([_git("show", f"{rev}:{n}", root=root).stdout
                    for n in sorted(listed) if paths.matches("manifest", n)])


def _head() -> dict[str, Record]:
    return records([p.read_text(encoding="utf-8") for p in paths.each("manifest").values()])


def _run(*args: str) -> str:
    done = _git(*args)
    if done.returncode:
        raise SystemExit(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout.strip()


def set_in(history: Iterable[tuple[str, int | None]], version: int) -> str | None:
    """The commit that set `version`: `history` is each commit that changed a registry file, newest
    first, with the file's version there (None where the file is gone), read only as far as the
    walk goes; the answer is the oldest of the newest commits whose version is `version`."""
    found = None
    for commit, v in history:
        if v != version:
            break
        found = commit
    return found


def _version_at(commit: str, path: str) -> int | None:
    """The file's version at a commit; None where it is gone, is not JSON, or has no version."""
    done = _git("show", f"{commit}:{path}")
    try:
        version = json.loads(done.stdout).get("version") if done.returncode == 0 else None
    except json.JSONDecodeError:
        return None
    return version if isinstance(version, int) else None


def _set_at(profile: str, version: int) -> str:
    if _run("rev-parse", "--is-shallow-repository") == "true":
        raise SystemExit("a shallow clone's history is cut: fetch it whole (git fetch --unshallow)")
    path = paths.template("profile", profile)
    commits = _run("log", "--first-parent", "--format=%H", "HEAD", "--", path).split()
    commit = set_in(((c, _version_at(c, path)) for c in commits), version)
    if commit is None:
        raise SystemExit(f"{profile}: no commit of HEAD's history set version {version} in {path}")
    return commit


def wanted(versions: Mapping[str, int]) -> list[tuple[str, str]]:
    """The tags the registry asks for, with their profiles: one for each version of 1 or more."""
    return [(tag(p, v), p) for p, v in sorted(versions.items()) if v >= 1]


def make_tags(versions: Mapping[str, int], tagged: Callable[[str], bool],
              set_at: Callable[[str, int], str], make: Callable[[str, str], None]) -> list[str]:
    """Make each tag the registry asks for that does not exist, at the commit that set its
    version; returns what was done, a line each."""
    done = []
    for t, p in wanted(versions):
        if tagged(t):
            done.append(f"{t} exists, kept")
        else:
            commit = set_at(p, versions[p])
            make(t, commit)
            done.append(f"{t} created at {commit}")
    return done


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("command", choices=["check", "tag"])
    ap.add_argument("--push", action="store_true", help="push each tag made to origin")
    args = ap.parse_args()
    if args.command == "tag":
        def make(t: str, commit: str) -> None:
            if not _tagged(t):
                _run("tag", "-a", t, "-m", f"spec/zarrify.md convention {t.removeprefix('zarrify-')}", commit)
            elif _run("rev-list", "-n", "1", t) != commit:
                raise SystemExit(f"{t} is at {_run('rev-list', '-n', '1', t)} here, not at {commit}")
            if args.push:
                _run("push", "origin", f"refs/tags/{t}")

        def pushed(t: str) -> bool:
            return bool(_run("ls-remote", "--tags", "origin", f"refs/tags/{t}"))
        for line in make_tags(registry(), pushed if args.push else _tagged, _set_at, make):
            print(line)
        return 0
    versions = registry()
    for m in unchecked(versions, _tagged, _manifest_at):
        print(f"warning: {m}", file=sys.stderr)
    found = problems(versions, _tagged, _manifest_at, _head())
    for m in found:
        print(m, file=sys.stderr)
    if not found:
        print("versions: every tagged convention gives its tag's outputs, or its version was raised")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
