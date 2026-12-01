"""The records of past states (spec/history/, design/conformance/) as git tags: for each record, the
commit of main at which the state it records was current, a tag name for it, and its path there, so
that the records can leave the tree and a link to one can name it at its tag.

    uv run python tools/history_tags.py table     # the tags, as Markdown (design/HISTORY.md, a PR's body)
    uv run python tools/history_tags.py verify    # fail on a path or a linked anchor a tag lacks
    uv run python tools/history_tags.py apply     # create the tags, here only: it never pushes
    uv run python tools/history_tags.py rewrite   # point the links to the records at their tags

A record's commit is, of main's (`--rev`, origin/main by default), the newest:

1. at which a live document (any path but a record's) has the record's exact bytes;
2. else, for a revision `<NAME>.r<N>.md`, at which a document that step 1 found for another revision
   of `<NAME>` reads "revision N" (its revision line);
3. else, and for a revision log (REVISIONS.md) and a round's notes (`r<N>/`), that last changed the
   record, at the record's own path.

A record's tag is `history/<area>[-<name>]-r<N>` for a revision (the name left out where it is the
area's own document's), `history/<area>-revisions` for a revision log and `history/<area>-round-r<N>`
for a round's notes, `<area>` being its directory's present name (`AREAS`).
"""

from __future__ import annotations

import argparse
import posixpath
import re
import subprocess
import sys
from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path

import paths
import relink

sys.path.insert(1, str(paths.ROOT / "spec" / "tools"))  # blocks.py's and sections.py's home, until they move here
import blocks
import sections

HISTORY = ("spec/history", "design/conformance")  # the records' directories
AREAS = {"archive": "vzip", "virtualize": "zarrify"}  # a directory of records, by its present name
BLOB_URL = "https://github.com/d-v-b/refkv/blob"
REVISION = re.compile(r"(?:^|/)(?P<name>[^/]+)\.r(?P<n>\d+(?:\.\d+)*)\.md$")
ROUND = re.compile(r"(?:^|/)r(?P<n>\d+)/[^/]+$")
LOG = re.compile(r"(?:^|/)REVISIONS\.md$")
REVISION_LINE = re.compile(r"\brevision:?\s*(\d+(?:\.\d+)*)\b", re.IGNORECASE)
ANCHOR = re.compile(r"#([\w.-]*[\w-])")  # a URL's anchor, without a sentence's punctuation after it
HTML_ANCHOR = re.compile(r"""<a\s+(?:id|name)=["']([^"']+)["']""")
ZERO = "0" * 40


class HistoryError(Exception):
    """A record, a tag or a revision that the tool cannot place."""


def git(root: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=root, check=True, capture_output=True, text=True).stdout


def is_record(path: str) -> bool:
    """Whether `path` is a record's: a revision's, a revision log's or a round's notes', wherever."""
    return bool(REVISION.search(path) or ROUND.search(path) or LOG.search(path))


@dataclass(frozen=True)
class Record:
    file: str  # the record's path in the tree
    tag: str
    commit: str
    path: str  # the record's path at the commit, or the live document's
    found_by: str  # "blob", "revision" or "last change"
    subject: str  # the commit's subject

    def url(self) -> str:
        return f"{BLOB_URL}/{self.tag}/{self.path}"


@dataclass(frozen=True)
class History:
    """Main's commits, newest first, each with the blob each path it changed has after it."""

    commits: list[tuple[str, list[tuple[str, str]]]]

    @classmethod
    def read(cls, root: Path, rev: str) -> History:
        out = git(root, "-c", "log.showRoot=true", "log", "--raw", "--no-renames", "--no-abbrev", "--format=C %H", rev)
        commits: list[tuple[str, list[tuple[str, str]]]] = []
        for line in out.splitlines():
            if line.startswith("C "):
                commits.append((line[2:], []))
            elif line.startswith(":"):
                meta, path = line.split("\t", 1)
                commits[-1][1].append((path, meta.split()[3]))
        return cls(commits)

    def with_blob(self, blob: str) -> tuple[str, str] | None:
        """The newest (commit, path) at which a path not a record's has `blob`."""
        for commit, changes in self.commits:
            for path, b in changes:
                if b == blob and not is_record(path):
                    return commit, path
        return None

    def changes_of(self, paths_: Iterable[str]) -> list[tuple[str, str, str]]:
        """(commit, path, blob) of each change to one of `paths_`, newest first."""
        wanted = set(paths_)
        return [(c, p, b) for c, changes in self.commits for p, b in changes if p in wanted and b != ZERO]


def blobs(root: Path, ids: list[str]) -> dict[str, str]:
    """The text of each blob of `ids`."""
    if not ids:
        return {}
    out = subprocess.run(["git", "cat-file", "--batch"], cwd=root, check=True, capture_output=True,
                         input="\n".join(ids).encode() + b"\n").stdout
    texts: dict[str, str] = {}
    i = 0
    for blob in ids:
        header_end = out.index(b"\n", i)
        size = int(out[i:header_end].split()[2])
        texts[blob] = out[header_end + 1 : header_end + 1 + size].decode("utf-8", "replace")
        i = header_end + 1 + size + 1
    return texts


def revision_of(text: str) -> str | None:
    """The revision a document's revision line, near its top, reads."""
    m = REVISION_LINE.search("\n".join(text.splitlines()[:20]))
    return m.group(1) if m else None


def tag_of(file: str) -> str:
    """The tag name of the record at `file`."""
    parts = file.split("/")
    area = next((AREAS[p] for p in parts if p in AREAS), None)
    if area is None:
        raise HistoryError(f"{file}: in no directory of records ({', '.join(AREAS)})")
    if m := REVISION.search(file):
        name = m.group("name").lower()
        own = name in {a for a, present in AREAS.items() if present == area}
        return f"history/{area}{'' if own else '-' + name}-r{m.group('n')}"
    if m := ROUND.search(file):
        return f"history/{area}-round-r{m.group('n')}"
    if LOG.search(file):
        return f"history/{area}-revisions"
    raise HistoryError(f"{file}: neither a revision (<name>.r<N>.md), a revision log nor a round's notes (r<N>/)")


def records(root: Path, rev: str) -> list[Record]:
    """Every record of the tree, placed on main (`rev`)."""
    files = sorted(git(root, "ls-files", "-z", "--", *HISTORY).split("\0")[:-1])
    history = History.read(root, rev)
    placed: dict[str, tuple[str, str, str]] = {}  # file: (commit, path, found by)
    for f in files:
        tag_of(f)  # a record the tool can name
        if REVISION.search(f) and (hit := history.with_blob(git(root, "rev-parse", f"HEAD:{f}").strip())):
            placed[f] = (*hit, "blob")
    lineage: dict[tuple[str, str], set[str]] = {}  # (directory, name): the live paths step 1 found
    for f, (_, path, _) in placed.items():
        m = REVISION.search(f)
        assert m is not None
        lineage.setdefault((posixpath.dirname(f), m.group("name")), set()).add(path)
    for f in files:
        m = REVISION.search(f)
        if f in placed or m is None:
            continue
        changes = history.changes_of(lineage.get((posixpath.dirname(f), m.group("name")), set()))
        texts = blobs(root, sorted({b for _, _, b in changes}))
        hit = next(((c, p) for c, p, b in changes if revision_of(texts[b]) == m.group("n")), None)
        if hit:
            placed[f] = (*hit, "revision")
    out = []
    for f in files:
        if f not in placed:
            # a round's notes all at the round's last change
            where = posixpath.dirname(f) if ROUND.search(f) else f
            last = git(root, "log", "-1", "--format=%H", rev, "--", where).strip()
            if not last:
                raise HistoryError(f"{f}: not on {rev}")
            placed[f] = (last, f, "last change")
        commit, path, how = placed[f]
        subject = git(root, "log", "-1", "--format=%s", commit).strip()
        out.append(Record(f, tag_of(f), commit, path, how, subject))
    return out


def table(rows: list[Record]) -> str:
    """The records' tags as a Markdown table."""
    lines = ["| Tag | Commit | Subject | Record | Path at the tag | Found by |", "|---|---|---|---|---|---|"]
    for r in rows:
        subject = r.subject.replace("|", "\\|")
        lines.append(f"| `{r.tag}` | {r.commit[:12]} | {subject} | {r.file} | {r.path} | {r.found_by} |")
    return "\n".join(lines) + "\n"


def text_files(root: Path) -> list[tuple[str, str]]:
    """(path, text) of each tracked text file outside the records and the files relink leaves."""
    out = []
    for here in sorted(git(root, "ls-files", "-z").split("\0")[:-1]):
        f = root / here
        if here.startswith(tuple(f"{d}/" for d in HISTORY)) or relink.excluded(here):
            continue
        if f.is_symlink() or not f.is_file():
            continue
        data = f.read_bytes()
        if b"\0" in data:
            continue
        try:
            out.append((here, data.decode("utf-8")))
        except UnicodeDecodeError:
            continue
    return out


def inbound(here: str, text: str, by_file: dict[str, Record]) -> list[tuple[int, int, Record, str]]:
    """(start, end, record, anchor) of each link of `text` (the file at `here`) to a record: a relative
    Markdown link's target, or a URL of the record on main (its path), the span being what a link to
    the record's tag replaces."""
    out = []
    if here.endswith(".md"):
        for m in blocks.LINKS.finditer(text):
            group = "target" if m.group("inline") else "reftarget" if m.group("ref") else None
            if group is None or not blocks.is_relative(m.group(group)):
                continue
            path, _, anchor = m.group(group).partition("#")
            if (r := by_file.get(blocks.resolve(path, here))) is not None:
                out.append((m.start(group), m.start(group) + len(path), r, anchor))
    for m in relink.MAIN_URL.finditer(text):
        path = m.group("path")
        core = path.rstrip(".,;:!")  # a sentence's punctuation after the URL
        if (r := by_file.get(core)) is not None:
            if core != path:
                out.append((m.start(), m.end() - len(path) + len(core), r, ""))
                continue
            anchor = a.group(1) if (a := ANCHOR.match(text, m.end())) else ""
            out.append((m.start(), m.end(), r, anchor))
    return sorted(out, key=lambda x: x[0])


def anchors_of(text: str) -> set[str]:
    """A Markdown document's anchors: its headings', and its HTML anchors' ids."""
    return {h.anchor for h in sections.parse_headings("", text)} | set(HTML_ANCHOR.findall(text))


def verify(root: Path, rows: list[Record]) -> list[str]:
    """What a tag lacks: the record's path at its commit, or a heading a link of the tree names."""
    commits: dict[str, str] = {}
    errors = [f"{r.tag}: at both {commits[r.tag][:12]} and {r.commit[:12]}" for r in rows
              if commits.setdefault(r.tag, r.commit) != r.commit]
    ids: dict[str, str] = {}  # each record's blob at its tag
    for r in rows:
        if exists(root, f"{r.commit}:{r.path}"):
            ids[r.file] = git(root, "rev-parse", f"{r.commit}:{r.path}").strip()
        else:
            errors.append(f"{r.file}: no {r.path} at {r.commit[:12]} ({r.tag})")
    texts = blobs(root, sorted(set(ids.values())))
    by_file = {r.file: r for r in rows}
    for here, text in text_files(root):
        for _, _, r, anchor in inbound(here, text, by_file):
            if anchor and r.file in ids and anchor not in anchors_of(texts[ids[r.file]]):
                errors.append(f"{here}: #{anchor}: no such heading in {r.path} at {r.tag}")
    return errors


def exists(root: Path, obj: str) -> bool:
    return subprocess.run(["git", "cat-file", "-e", obj], cwd=root, capture_output=True, check=False).returncode == 0


def apply(root: Path, rows: list[Record]) -> list[str]:
    """Create each record's tag at its commit, locally; the tags it created."""
    created = []
    tags: dict[str, str] = {}
    for r in rows:
        if tags.setdefault(r.tag, r.commit) != r.commit:
            raise HistoryError(f"{r.tag}: at both {tags[r.tag][:12]} and {r.commit[:12]}")
    for tag, commit in tags.items():
        if exists(root, f"refs/tags/{tag}"):
            have = git(root, "rev-parse", f"refs/tags/{tag}^{{commit}}").strip()
            if have != commit:
                raise HistoryError(f"{tag}: exists at {have[:12]}, not {commit[:12]}")
            continue
        git(root, "tag", tag, commit)
        created.append(tag)
    return created


def rewrite(root: Path, rows: list[Record]) -> tuple[list[str], list[str]]:
    """Point each link of the tree to a record at the record's tag; the files changed, and each
    mention of a record's directory it leaves (a directory's link, a path written out)."""
    by_file = {r.file: r for r in rows}
    changed: list[str] = []
    left: list[str] = []
    # a path of a record's directory, but in a URL (a tag's, or a pinned commit's)
    mention = re.compile(rf"(?<![\w./-])(?:\.\./)*(?:{'|'.join(map(re.escape, HISTORY))})(?:/[\w./-]*)?")
    for here, text in text_files(root):
        out: list[str] = []
        pos = 0
        for start, end, r, _ in inbound(here, text, by_file):
            out += [text[pos:start], r.url()]
            pos = end
        new = "".join([*out, text[pos:]])
        left += [f"{here}: {m.group(0)}" for m in mention.finditer(new)]
        if new != text:
            (root / here).write_bytes(new.encode("utf-8"))
            changed.append(here)
    return changed, left


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="history_tags.py", description="The records of past states as git tags.")
    parser.add_argument("command", choices=["table", "verify", "apply", "rewrite"])
    parser.add_argument("--rev", default="origin/main", help="main, whose commits the tags name (origin/main)")
    args = parser.parse_args(argv[1:])
    try:
        rows = records(paths.ROOT, args.rev)
        if args.command == "table":
            print(table(rows), end="")
        elif args.command == "verify":
            errors = verify(paths.ROOT, rows)
            for e in errors:
                print(e, file=sys.stderr)
            print(f"{len({r.tag for r in rows})} tags of {len(rows)} records: {len(errors)} errors")
            return 1 if errors else 0
        elif args.command == "apply":
            for tag in apply(paths.ROOT, rows):
                print(tag)
        else:
            changed, left = rewrite(paths.ROOT, rows)
            for f in changed:
                print(f)
            for m in left:
                print(f"left: {m}", file=sys.stderr)
    except HistoryError as e:
        print(f"history_tags: {e}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
