"""Checks the changelogs of the format documents (formats/<name>/spec.md), and of the documents
directly in spec/ that keep one (the hubs: spec/<name>.md, its changes in spec/changes/<name>/), in
the form spec/zarrify.md's Profiles section gives
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#profiles>: one file per change,
formats/<name>/changes/<date>-<slug>.md, a paragraph `Changed <date>[, with no change to any
output]: ...` (or another qualifier after the date) with the date of its name; and in the document,
after its version line, the pointer to that directory, then `Added <date>.` or, for a document
older than its changelog, the pointer to the history.

    uv run python tools/changelog.py check [--base REF]

With `--base`, a format's document whose text outside its changelog (and outside the blocks
generated from the registry, which the site renders) differs from its text at the merge base of REF and HEAD must have a
change file that the merge base does not: a change to a profile's normative text records itself.
The merge base, not REF, so that a branch behind REF is not charged with REF's own changes. A
document that moved since is compared with its text at its old path, and a change file that moved
is not one added, so that a move hides no change. One
file per change, so that two PRs that change one document add two files rather than edit one
paragraph: no document directly in spec/ holds a change of its own (`Changed` and a digit in its
prose, outside code), and a directory spec/changes/<name>/ makes spec/<name>.md a hub, whose
document links it.
"""

from __future__ import annotations

import argparse
import posixpath
import re
import subprocess
import sys
from dataclasses import dataclass

import paths

ROOT = paths.ROOT

CHANGED = re.compile(r"Changed (\d{4}-\d{2}-\d{2})(?:, [^:]+)?: \S")
# a change in a document's prose, however wrapped, indented or dated; a fence's line (CommonMark:
# up to three spaces, then three or more of one character); and a code span, which may quote a change
CHANGED_TEXT = re.compile(r"\bChanged \d")
FENCE_LINE = re.compile(r" {0,3}(`{3,}|~{3,})(.*)")
CODE_SPAN = re.compile(r"(`+)(?:(?!\1).)+?\1")
ADDED = re.compile(r"Added (\d{4}-\d{2}-\d{2})\.")
HISTORY = "Changes before 2026-10-22 are recorded in"
POINTER = "Changes: "
FILE = re.compile(r"(\d{4}-\d{2}-\d{2})-[a-z0-9]+(?:-[a-z0-9]+)*\.md")
GENERATED = re.compile(r"<!-- profiles:[\w-]+ -->.*?<!-- /profiles -->", re.DOTALL)
# the marker comments of a table written from its source (tools/tables.py): the table between them
# is the document's own text, and a change to it is one to the document
TABLE_MARKER = re.compile(r"^<!-- (?:generated:[\w-]+|/generated) -->\n", re.MULTILINE)


@dataclass
class Changelog:
    entries: list[str]  # each paragraph's text, its lines joined by spaces
    start: int  # the changelog's first and last line + 1, of the document's lines
    end: int


def paragraphs(lines: list[str], start: int) -> list[tuple[int, int]]:
    """The (first, last + 1) lines of each paragraph from line `start` on."""
    out, i = [], start
    while i < len(lines):
        if not lines[i].strip():
            i += 1
            continue
        j = i
        while j < len(lines) and lines[j].strip():
            j += 1
        out.append((i, j))
        i = j
    return out


def changelog(text: str, version: str = "Convention version: ") -> Changelog | None:
    """The document's changelog: the paragraphs after its version line's that are a change, the
    pointer, `Added` or the history's pointer."""
    lines = text.split("\n")
    first = next((i for i, line in enumerate(lines) if line.startswith(version)), None)
    if first is None:
        return None
    paras = paragraphs(lines, first)
    entries, start, end = [], paras[0][1], paras[0][1]
    for a, b in paras[1:]:
        p = " ".join(line.strip() for line in lines[a:b])
        if not p.startswith(("Changed ", "Added ", HISTORY, POINTER)):
            break
        entries.append(p)
        end = b
    return Changelog(entries, start, end)


def hubs() -> dict[str, str]:
    """The documents that are not a format's, by name, from the root: spec/<name>.md for each
    directory spec/changes/<name>/, which holds its change files. Their changes are recorded in the
    same form, but not checked against a base. A document named may be missing."""
    there = ROOT / paths.rel(paths.CHANGES)
    if not there.is_dir():
        return {}
    return {d.name: f"{paths.rel(paths.SPEC)}/{d.name}.md" for d in sorted(there.iterdir()) if d.is_dir()}


def changes_dir(name: str, hub: bool = False) -> str:
    """The directory of a document's change files, from the root: a hub's, or a format's."""
    return f"{paths.rel(paths.CHANGES)}/{name}" if hub else paths.template("changes", name)


def prose(text: str) -> str:
    """A document's text but its fenced code blocks (one left open runs to the end) and code spans."""
    out, fence = [], None
    for line in text.split("\n"):
        m = FENCE_LINE.fullmatch(line)
        if fence is None:
            if m is not None and not (m.group(1)[0] == "`" and "`" in m.group(2)):
                fence = m.group(1)
            else:
                out.append(line)
        elif m is not None and m.group(1)[0] == fence[0] and len(m.group(1)) >= len(fence) and not m.group(2).strip():
            fence = None
    return CODE_SPAN.sub("", "\n".join(out))


def inline(text: str) -> bool:
    """Whether a document holds a change of its own: `Changed` and a digit in its prose."""
    return CHANGED_TEXT.search(prose(text)) is not None


def pointer(name: str) -> str:
    """The pointer a format's document has after its version line: labeled `changes/<name>/`
    wherever the directory is, so that a move of the document or of its changes rewrites the link
    alone."""
    there = posixpath.relpath(changes_dir(name), posixpath.dirname(paths.template("spec", name)))
    return f"{POINTER}[changes/{name}/]({there}/), one file per change."


def changes(name: str, hub: bool = False) -> dict[str, str]:
    """A document's change files: each one's name and text."""
    return {p.name: p.read_text(encoding="utf-8") for p in sorted((ROOT / changes_dir(name, hub)).glob("*.md"))}


def change_problems(name: str, files: dict[str, str], hub: bool = False) -> list[str]:
    out = []
    for file, text in files.items():
        where = f"{changes_dir(name, hub)}/{file}"
        m = FILE.fullmatch(file)
        if m is None:
            out.append(f"{where}: not named `<date>-<slug>.md`")
            continue
        body = text.strip()
        c = CHANGED.match(" ".join(body.split()))
        if "\n\n" in body or c is None:
            out.append(f"{where}: not one paragraph `Changed <date>[, with no change to any output]: ...`")
        elif c.group(1) != m.group(1):
            out.append(f"{where}: dated {c.group(1)}, and named for {m.group(1)}")
        elif not body.endswith("."):
            out.append(f"{where}: does not end in a period")
    return out


def problems_of(name: str, text: str, files: dict[str, str], version: str = "Convention version: ") -> list[str]:
    """The problems of a format's document `name`.md and its change files."""
    log = changelog(text, version)
    if log is None:
        return [f"{name}.md: no version line"]
    out = change_problems(name, files)
    if any(e.startswith("Changed ") for e in log.entries):
        out.append(f"{name}.md: a change is in the document: move it to {changes_dir(name)}/<date>-<slug>.md")
    if pointer(name) not in log.entries:
        out.append(f"{name}.md: no `{pointer(name)}` after the version line")
    last = log.entries[-1] if log.entries else ""
    m = ADDED.fullmatch(last)
    if m is None and not last.startswith(HISTORY):
        out.append(f"{name}.md: the changelog does not end in `Added <date>.` or the history's pointer")
    elif m is not None and any(f[:10] < m.group(1) for f in files if FILE.fullmatch(f)):
        out.append(f"{name}.md: a change is dated before the document was added")
    return out


def hub_problems(name: str, path: str) -> list[str]:
    """The problems of a hub's changelog: its change files, and its document's link to them."""
    text = (ROOT / path).read_text(encoding="utf-8")
    out = change_problems(name, changes(name, hub=True), hub=True)
    there = posixpath.relpath(changes_dir(name, hub=True), posixpath.dirname(path))
    if f"]({there}/)" not in text:
        out.append(f"{path}: no link to {there}/")
    return out


def spec_problems() -> list[str]:
    """Each document in spec/ that holds a change of its own: its changes go to spec/changes/<name>/,
    which makes it a hub."""
    out = []
    for doc in sorted((ROOT / paths.rel(paths.SPEC)).glob("*.md")):
        if inline(doc.read_text(encoding="utf-8")):
            rel = doc.relative_to(ROOT).as_posix()
            out.append(f"{rel}: a change is in the document: move it to {paths.rel(paths.CHANGES)}/{doc.stem}/"
                       "<date>-<slug>.md")
    return out


def outside(text: str) -> str:
    """The document's text but its changelog, its blocks the site renders and the markers of its
    generated tables."""
    log = changelog(text)
    lines = text.split("\n")
    if log is not None:
        lines = lines[: log.start] + lines[log.end :]
    return TABLE_MARKER.sub("", GENERATED.sub("", "\n".join(lines)))


def git(*args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True, check=False)


def at(ref: str, rel: str) -> str | None:
    """The text of the file at `rel`, from the root, at `ref`, or None."""
    r = git("show", f"{ref}:{rel}")
    return r.stdout if r.returncode == 0 else None


@dataclass(frozen=True)
class Since:
    """A ref to compare the working tree with: the ref, the Markdown files it held, and each Markdown
    file of the tree that git pairs with one the ref held elsewhere (its path, to its path then), so
    that a document that moved since is compared with itself."""

    ref: str
    files: frozenset[str]
    moved: dict[str, str]


def since(ref: str) -> Since:
    listed = git("ls-tree", "-r", "-z", "--name-only", ref)  # (ls-tree takes no `*.md` pathspec)
    if listed.returncode != 0:
        sys.exit(f"changelog: cannot list {ref}: {listed.stderr.strip()}")
    status = git("diff", "-M", "-l0", "--name-status", "-z", ref, "--", "*.md")
    if status.returncode != 0:
        sys.exit(f"changelog: cannot compare the tree with {ref}: {status.stderr.strip()}")
    fields, i = status.stdout.split("\0"), 0
    moved: dict[str, str] = {}
    while i + 1 < len(fields):
        if fields[i].startswith("R"):
            moved[fields[i + 2]] = fields[i + 1]
            i += 3
        else:
            i += 3 if fields[i].startswith("C") else 2
    return Since(ref, frozenset(f for f in listed.stdout.split("\0") if f.endswith(".md")), moved)


def merge_base(ref: str) -> str:
    """The merge base of `ref` and HEAD: where the branch left `ref`, so what changed since it is the
    branch's own change."""
    r = git("merge-base", ref, "HEAD")
    if r.returncode != 0:
        sys.exit(f"changelog: no merge base of {ref} and HEAD (is the history shallow?): {r.stderr.strip()}")
    return r.stdout.strip()


def pointed(text: str, name: str, document: str) -> str | None:
    """The change directory, from the root, that the pointer of the document of the format `name`
    at `document` (with the text `text`) names, or None."""
    m = re.search(rf"^{re.escape(POINTER)}\[changes/{re.escape(name)}/\]\(([^)\s]+)\)", text, re.MULTILINE)
    return posixpath.normpath(posixpath.join(posixpath.dirname(document), m.group(1))) if m else None


def unrecorded(base: Since, name: str, text: str, label: str | None = None) -> str | None:
    """Why the change since `base` (named `label` in the message) to the document of the format
    `name`, whose text is now `text`, is not recorded, or None. A document that moved since is
    compared with its text at its old path, and its change files with the directory its pointer
    named there (git's pairing of change files is no guide: they are short, so a move that rewrites
    their links unpairs them, and many formats' directories hold a file of one name)."""
    document = paths.template("spec", name)
    was = base.moved.get(document, document)
    old = at(base.ref, was)
    if old is None or outside(old) == outside(text):
        return None
    there = pointed(old, name, was) or changes_dir(name)
    if all(f"{there}/{f}" in base.files for f in changes(name)):  # no change file the base lacked
        return f"{name}.md: its text changed since {label or base.ref}, and no file was added to {changes_dir(name)}/"
    return None


def check(base: str | None) -> list[str]:
    out = []
    left = since(merge_base(base)) if base is not None else None
    documents = paths.each("spec", ROOT)
    for name, path in documents.items():
        text = path.read_text(encoding="utf-8")
        out += problems_of(name, text, changes(name))
        if left is not None and (why := unrecorded(left, name, text, f"the merge base of {base} and HEAD")):
            out.append(why)
    for name, path in hubs().items():
        if (ROOT / path).is_file():
            out += hub_problems(name, path)
        else:
            out.append(f"{changes_dir(name, hub=True)}/: no document {path}")
    out += spec_problems()
    out += [f"{d.relative_to(ROOT).as_posix()}/: no document {name}"
            for name, d in sorted(paths.each("changes", ROOT).items()) if d.is_dir() and name not in documents]
    return out


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("command", choices=["check"])
    p.add_argument("--base", help="a git ref: each document whose text changed since the merge base of it and HEAD "
                                  "must record the change")
    args = p.parse_args()
    found = check(args.base)
    for line in found:
        print(line)
    if found:
        print(f"changelog: {len(found)} problem(s); spec/zarrify.md's Profiles section gives the form", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
