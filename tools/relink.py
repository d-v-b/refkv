"""Rewrite the repository's links and path mentions after files move: run it after `git mv` (and a
change of tools/paths.py's templates), before committing.

    git mv <old> <new>                       # and the change of the templates
    uv run python tools/relink.py            # rewrite the working tree
    uv run python tools/relink.py --check    # change nothing; fail if a run would change anything

The moves are the index's renames (`git diff --cached -M`): each file's, and each directory's whose
files all left it, most of them for one place. Over every tracked text file but the changelog, the
redirects and CLAUDE.md (`EXCLUDED_FILES`), it rewrites:

- a relative Markdown link (a `.md` file's), read from where its file was (a file that moved links
  from its old place) and written from where the file is, keeping its `#anchor` and `?query`;
- a URL of a file on main (`https://github.com/d-v-b/refkv/blob/main/<path>`, its `tree/`, and its
  raw form);
- an old path written out (a label, a docstring, a comment, a `Usage:` line), the longest first, and
  only a whole path: neither `a/b.md` in `a/b.md.orig`, `a/b.md-c` or `a/b.mdx`, nor in `x/a/b.md`
  (which is relative to something else) nor in a URL of another revision;
- a template written with a placeholder (`<p>`, `{p}`, `<name>`, `<format>` ...), from the old
  templates (`--old-templates`, HEAD's tools/paths.json by default) to tools/paths.py's, and each
  `--placeholder OLD=NEW` (a kind's that is new has no old template);

but in a dated change note (a format's `changes`, or a hub's under spec/changes/: `record`), a record
of its day, only its links and URLs, which name a document and follow it: a path or a template its
prose writes out says where things were that day, and stays;

and redirects each moved Markdown file that the documentation site renders from its old docname to
its new one (docs-site/moved.json, which docs-site/conf.py's `publish_moved` reads). A path that
still exists is not an old one, and a link a moved file already writes from its new place stays, so
a second run changes nothing. It warns of a moved file's link that names no file from either place,
or a different file from each.
"""

from __future__ import annotations

import argparse
import json
import posixpath
import re
import runpy
import subprocess
import sys
from collections import Counter
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path

import blocks
import paths
from sphinx.util.matching import Matcher

MOVED = f"{paths.rel(paths.DOCS_SITE)}/moved.json"  # the site's redirects: old docname to new
PAGES = ("to", "else")  # the pages of a redirect to two (`is_redirect`)
# the changelog, which names the paths of each release's time; the redirects' old docnames; and the
# agents' instructions, which an agent does not edit: a move's PR asks the user to update CLAUDE.md
EXCLUDED_FILES = ("CHANGELOG.md", MOVED, "CLAUDE.md")
# a URL of a file on main, and the path it names
MAIN_URL = re.compile(
    r"(?P<base>https://github\.com/d-v-b/refkv/(?:blob|tree)/main/"
    r"|https://raw\.githubusercontent\.com/d-v-b/refkv/(?:refs/heads/)?main/)"
    r"(?P<path>[^\s()\"'`#?<>\[\]]*)")
# a placeholder's spellings, in pairs: the name's (`{p}`) and, where the prose has one, the module's (`{m}`)
SPELLINGS = (("<p>", "<m>"), ("{p}", "{m}"), ("<name>", "<module>"), ("{name}", "{module}"),
             ("<format>", None), ("<profile>", None), ("<dir>", None), ("{profile}", None))
PATH_CHARS = r"[\w.@+%~<>{}/-]"  # what a path written out is made of


class RelinkError(Exception):
    """The index's renames, or an argument, that relink cannot read."""


def git(root: Path, *args: str) -> str:
    return subprocess.run(["git", *args], cwd=root, check=True, capture_output=True, text=True).stdout


def with_parents(files: Iterable[str]) -> frozenset[str]:
    """Every path of `files`, and every directory above one."""
    out: set[str] = set()
    for f in files:
        out.add(f)
        d = f
        while "/" in d:
            d = d.rpartition("/")[0]
            out.add(d)
    return frozenset(out)


@dataclass(frozen=True)
class Moves:
    """The index's moves, and the paths before (HEAD's) and after them (the index's)."""

    files: dict[str, str]  # each renamed file's old path, to its new one
    dirs: dict[str, str]  # each directory no file is left in, to where its files went
    old: frozenset[str]  # HEAD's files and directories
    new: frozenset[str]  # the index's files and directories

    def map(self, path: str) -> str | None:
        """Where the old `path` (a file's, a directory's, or one below a moved directory) is now; None
        for a path that did not move."""
        if path in self.files:
            return self.files[path]
        d = path
        while True:
            if d in self.dirs:
                return self.dirs[d] + path[len(d):]
            if "/" not in d:
                return None
            d = d.rpartition("/")[0]

    def moved(self, path: str) -> str | None:
        """Where the old `path` is now, if it moved and is not a path of the new tree too."""
        return None if path in self.new else self.map(path)


def parse_renames(name_status: str) -> dict[str, str]:
    """The renames of `git diff --name-status -z` output: each old path, to its new one."""
    fields = name_status.split("\0")
    if fields[-1] == "":
        fields.pop()
    renames: dict[str, str] = {}
    i = 0
    while i < len(fields):
        status = fields[i]
        width = 3 if status[:1] in {"R", "C"} else 2
        if not re.fullmatch(r"[ACDMRTUXB]\d*", status) or i + width > len(fields):
            raise RelinkError(f"unreadable rename map at {status!r}: not `git diff --name-status -z` output")
        if status[0] == "R":
            renames[fields[i + 1]] = fields[i + 2]
        i += width
    return renames


def moves_from(renames: dict[str, str], old: frozenset[str], new: frozenset[str]) -> Moves:
    """The moves of `renames` (old path to new): each directory no file is left in, to where most of
    its files went; and each file, to its place in its directory's new home where git's pairing of
    identical files put it elsewhere."""
    votes: dict[str, Counter[str]] = {}
    for o, n in renames.items():
        op, np_ = o.split("/"), n.split("/")
        k = 0  # how many of the path's last components the move kept
        while k < min(len(op), len(np_)) - 1 and op[-1 - k] == np_[-1 - k]:
            k += 1
        for j in range(1, k + 1):
            votes.setdefault("/".join(op[:-j]), Counter())["/".join(np_[:-j])] += 1
    dirs: dict[str, str] = {}
    for d, counts in sorted(votes.items()):
        if d in new or d not in old:
            continue  # a directory still in use
        ranked = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))
        if 2 * ranked[0][1] > counts.total():
            dirs[d] = ranked[0][0]
    files = dict(renames)
    added = set(renames.values())
    homes = Moves({}, dirs, old, new)
    for o, n in sorted(renames.items()):
        home = homes.map(o)
        if home is not None and home != n and home in added:
            files[o] = home
    if clash := sorted(t for t, c in Counter(files.values()).items() if c > 1):
        raise RelinkError(f"unresolvable rename map: several files move to {clash[0]}")
    return Moves(files, dirs, old, new)


def chained(raw: str) -> str | None:
    """A path of `git diff --raw --no-renames -z` output that a chain or a cycle of moves both empties
    and fills: its old file is now at another changed path, and its new file was at another
    (`git mv a/y a/z; git mv a/x a/y`, or a swap). git reports such a path as modified and pairs
    none of the chain's moves, so `moves_from` never sees it. It finds a chain of files moved
    unchanged, as `git mv` leaves them in the index, and none through an empty file (an emptied
    file whose text another took looks the same by blobs, and is common)."""
    fields = raw.split("\0")
    empty = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"  # the empty file's blob, which many paths hold
    left: dict[str, set[str]] = {}  # each blob a changed path held at HEAD, to those paths
    came: dict[str, set[str]] = {}  # each blob a changed path holds now, to those paths
    modified: dict[str, tuple[str, str]] = {}
    for meta, path in zip(fields[0::2], fields[1::2], strict=False):
        _, _, old, new, status = meta.removeprefix(":").split(" ")
        if status in {"D", "M"}:
            left.setdefault(old, set()).add(path)
        if status in {"A", "M"}:
            came.setdefault(new, set()).add(path)
        if status == "M":
            modified[path] = (old, new)
    return next((p for p, (o, n) in sorted(modified.items())
                 if empty not in (o, n) and came.get(o, set()) - {p} and left.get(n, set()) - {p}), None)


def read_moves(root: Path) -> Moves:
    """The index's moves, against HEAD."""
    if chain := chained(git(root, "diff", "--cached", "--raw", "--no-renames", "--no-abbrev", "-z", "HEAD")):
        raise RelinkError(f"unresolvable rename map: {chain} both moves and is moved to; move it in two commits")
    renames = parse_renames(git(root, "diff", "--cached", "-M", "-l0", "--name-status", "-z", "HEAD"))
    if not renames:
        raise RelinkError("no renames in the index: run relink after `git mv`")
    old = with_parents(git(root, "ls-tree", "-r", "-z", "--name-only", "HEAD").split("\0")[:-1])
    new = with_parents(git(root, "ls-files", "-z").split("\0")[:-1])
    return moves_from(renames, old, new)


def placeholder_table(old: dict[str, str], new: dict[str, str]) -> dict[str, str]:
    """Each changed template, as the prose spells it (`formats/<p>/fixtures`), to the new template, spelled
    alike."""
    table: dict[str, str] = {}
    for kind in sorted(old.keys() & new.keys()):
        if old[kind] == new[kind]:
            continue
        for p, m in SPELLINGS:
            for mm in dict.fromkeys((m or p, p)):  # the module's spelling, or the name's for it
                before = old[kind].replace("{p}", p).replace("{m}", mm).rstrip("/")
                table.setdefault(before, new[kind].replace("{p}", p).replace("{m}", mm).rstrip("/"))
    return table


def read_templates(text: str) -> dict[str, str]:
    """Templates from JSON: tools/paths.json (its `templates`), or an object of kind to template."""
    try:
        data = json.loads(text)
    except json.JSONDecodeError as e:
        raise RelinkError(f"old templates: not JSON ({e})") from e
    if isinstance(data, dict) and isinstance(data.get("templates"), dict):
        data = data["templates"]
    if not (isinstance(data, dict) and all(isinstance(k, str) and isinstance(v, str) for k, v in data.items())):
        raise RelinkError("old templates: not an object of kind to template")
    out: dict[str, str] = data
    for kind, t in out.items():
        if set(re.findall(r"\{[^}]*\}", t)) - {"{p}", "{m}"}:
            raise RelinkError(f"old templates: {kind}'s {t!r} has a placeholder other than {{p}} and {{m}}")
    return out


def boundary(text: str, i: int) -> bool:
    """Whether a path written out may end before `text[i]`: not inside a longer name (`a.md-b`, `a.mdx`,
    `a.md.orig`)."""
    if i >= len(text):
        return True
    if re.match(r"[\w-]", text[i]):
        return False
    return not (text[i] == "." and re.match(r"\w", text[i + 1 : i + 2]))


@dataclass
class Relinker:
    """One run's rewrites: `plain` is each old path (a file's or a directory's) and placeholder form, to
    its new one; `warnings` collects the links it leaves."""

    moves: Moves
    plain: dict[str, str]
    warnings: list[str] = field(default_factory=list[str])
    mention: re.Pattern[str] = field(init=False)

    def __post_init__(self) -> None:
        starts = sorted({k.split("/")[0] for k in self.plain}, key=lambda s: (-len(s), s))
        alternatives = "|".join(map(re.escape, starts)) or r"(?!)"
        self.mention = re.compile(rf"(?<![\w./-])(?:{alternatives})/{PATH_CHARS}*")

    def url(self, text: str) -> str:
        def one(m: re.Match[str]) -> str:
            path = m.group("path")
            core = path.rstrip(".,;:!")  # a sentence's punctuation after the URL
            new = self.moves.moved(core.rstrip("/"))
            if new is None:
                return m.group(0)
            return m.group("base") + new + ("/" if core.endswith("/") else "") + path[len(core):]

        return MAIN_URL.sub(one, text)

    def mentions(self, text: str) -> str:
        def one(m: re.Match[str]) -> str:
            run = m.group(0)
            for i in range(len(run), 0, -1):
                # a path of one name (`data`) only as a directory (`data/x`): alone, it is a word
                if run[:i] in self.plain and boundary(text, m.start() + i) and "/" in run[: i + 1]:
                    return self.plain[run[:i]] + run[i:]
            return run

        return self.mention.sub(one, text)

    def text(self, text: str, prose: bool = True) -> str:
        """`text`'s URLs of main rewritten, and with `prose` its paths and templates written out."""
        return self.mentions(self.url(text)) if prose else self.url(text)

    def link(self, target: str, here: str, was: str) -> str:
        """A link's target in the file at `here`, which was at `was`."""
        if not blocks.is_relative(target):
            return self.url(target)
        cut = min((i for i in (target.find("#"), target.find("?")) if i >= 0), default=len(target))
        path, rest = target[:cut], target[cut:]
        if not path:
            return target
        a, b = blocks.resolve(path, was), blocks.resolve(path, here)  # as read from each place
        if here == was:
            new = self.moves.moved(a)
            if new is None:
                return target
        else:
            if a == ".." or a.startswith("../"):
                return target
            new = self.moves.map(a)
            old_ok = a in self.moves.old or new is not None
            new = new or a
            if b in self.moves.new and (not old_ok or new == b):
                return target  # written from here already
            if not old_ok:
                self.warnings.append(f"{here}: {target}: names no file, from where the file was or is")
                return target
            if b in self.moves.new:
                self.warnings.append(f"{here}: {target}: names {a} from where the file was and {b} from here")
                return target
        return posixpath.relpath(new, posixpath.dirname(here) or ".") + ("/" if path.endswith("/") else "") + rest

    def markdown(self, text: str, here: str, was: str, prose: bool = True) -> str:
        """`text` with its links' targets rewritten as links, and the rest (code included) as text
        (`prose`: its paths and templates written out too)."""
        out: list[str] = []
        pos = 0
        for m in blocks.LINKS.finditer(text):
            out.append(self.text(text[pos : m.start()], prose))
            group = "target" if m.group("inline") else "reftarget" if m.group("ref") else None
            if group is None:
                out.append(self.text(m.group(0), prose))
            else:
                out.append(text[m.start() : m.start(group)] + self.link(m.group(group), here, was))
            pos = m.end()
        out.append(self.text(text[pos:], prose))
        return "".join(out)

    def rewrite(self, text: str, here: str, was: str) -> str:
        prose = not record(here)
        return self.markdown(text, here, was, prose) if here.endswith(".md") else self.text(text, prose)


def excluded(path: str) -> bool:
    return path in EXCLUDED_FILES


def record(path: str) -> bool:
    """Whether `path` is a dated change note, a file of a format's `changes` directory or of a hub's
    (`paths.CHANGES/<hub>/`): a record, whose prose relink leaves as it was written."""
    notes = posixpath.dirname(path)
    return paths.matches("changes", notes) or posixpath.dirname(notes) == paths.rel(paths.CHANGES)


def is_redirect(value: object) -> bool:
    """Whether `value` is an entry of docs-site/moved.json (docs-site/conf.py's `MOVED`): a page, or
    two (`PAGES`), with, optionally, `anchors`: an object of strings, fragments that `else` renames."""
    if isinstance(value, str):
        return True
    if not (isinstance(value, dict) and value.keys() - {"anchors"} == set(PAGES)):
        return False
    anchors = value.get("anchors", {})
    return (all(isinstance(value[role], str) for role in PAGES) and isinstance(anchors, dict)
            and all(isinstance(k, str) and k and isinstance(v, str) and v for k, v in anchors.items()))


def site_pages() -> Callable[[str], bool]:
    """Whether the documentation site renders a root-relative path: docs-site/conf.py's
    `include_patterns`, less its `exclude_patterns`."""
    conf = runpy.run_path(str(paths.DOCS_SITE / "conf.py"))
    include, exclude = Matcher(conf["include_patterns"]), Matcher(conf["exclude_patterns"])
    return lambda path: include(path) and not exclude(path)


def add_redirects(text: str | None, moves: Moves, pages: Callable[[str], bool]) -> str:
    """docs-site/moved.json's text (None: no file yet) with the old docname of each moved Markdown file
    the site renders (`pages`) redirected to its new one, an older docname that led to it too (one
    redirect, not two), and none from a docname that is a document again."""
    try:
        moved = json.loads("{}" if text is None else text)
    except json.JSONDecodeError as e:
        raise RelinkError(f"{MOVED}: not JSON ({e})") from e
    if not (isinstance(moved, dict) and all(is_redirect(v) for v in moved.values())):
        raise RelinkError(f'{MOVED}: not an object of old docname to new (or to {{"to", "else"[, "anchors"]}})')
    now = {o.removesuffix(".md"): n.removesuffix(".md") for o, n in moves.files.items()
           if o.endswith(".md") and n.endswith(".md") and pages(n)}
    gone = {o.removesuffix(".md"): n for o, n in moves.files.items() if o.endswith(".md") and o not in moves.new}
    # each redirect's pages, by key: one, or an entry's two (`{"to", "else"}`)
    targets = {k: {"": v} if isinstance(v, str) else {role: v[role] for role in PAGES} for k, v in moved.items()}
    if lost := sorted((k, page) for k, v in targets.items() for page, _, _ in (t.partition("#") for t in v.values())
                      if page in gone and page not in now):
        k, page = lost[0]
        raise RelinkError(f"{MOVED}: {k} redirects to {page}, which moves to {gone[page]}, a path the site does "
                          "not render: change or drop that redirect")

    def follow(target: str) -> str:
        page, hash_, fragment = target.partition("#")
        return now.get(page, page) + hash_ + fragment

    redirects: dict[str, str | dict[str, object]] = {  # an entry of two pages may hold `anchors` too
        k: follow(v) if isinstance(v, str) else {role: follow(t) if role in PAGES else t for role, t in v.items()}
        for k, v in moved.items()}
    redirects |= now
    return json.dumps({k: v for k, v in sorted(redirects.items()) if f"{k}.md" not in moves.new}, indent=2) + "\n"


def relink(root: Path, table: dict[str, str], pages: Callable[[str], bool],
           write: bool = True) -> tuple[list[str], list[str]]:
    """Rewrite the working tree under `root` for the index's moves (`table`: the placeholder forms to
    rewrite too; `pages`: whether the site renders a path): the files it changes (or would, with
    `write` False), and its warnings."""
    moves = read_moves(root)
    run = Relinker(moves, {o: n for o, n in moves.files.items() if o not in moves.new} | moves.dirs | table)
    was = {n: o for o, n in moves.files.items()}
    changed = []
    for here in sorted(git(root, "ls-files", "-z").split("\0")[:-1]):
        f = root / here
        if excluded(here) or f.is_symlink() or not f.is_file():
            continue
        data = f.read_bytes()
        if b"\0" in data:
            continue  # a binary file
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            continue
        new = run.rewrite(text, here, was.get(here, here))
        if new != text:
            changed.append(here)
            if write:
                f.write_bytes(new.encode("utf-8"))
    path = root / MOVED
    before = path.read_text(encoding="utf-8") if path.exists() else None
    after = add_redirects(before, moves, pages)
    if after != (before or "{}\n"):
        changed.append(MOVED)
        if write:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(after, encoding="utf-8")
    return changed, run.warnings


def placeholder(pair: str) -> tuple[str, str]:
    """A `--placeholder OLD=NEW` argument's pair."""
    before, sep, after = pair.partition("=")
    if not (sep and before and after):
        raise RelinkError(f"--placeholder {pair!r}: not OLD=NEW")
    return before.rstrip("/"), after.rstrip("/")


def main(argv: list[str], stdin: Callable[[], str] = sys.stdin.read) -> int:
    parser = argparse.ArgumentParser(prog="relink.py", description="Rewrite links and paths after `git mv`.")
    parser.add_argument("--old-templates", metavar="FILE",
                        help="the templates before the move, as JSON (tools/paths.json's form, or `-` for "
                             "stdin); HEAD's tools/paths.json by default")
    parser.add_argument("--placeholder", action="append", default=[], metavar="OLD=NEW",
                        help="another placeholder form to rewrite, such as a new kind's")
    parser.add_argument("--check", action="store_true", help="change nothing; fail if a run would change a file")
    args = parser.parse_args(argv[1:])
    try:
        if args.old_templates == "-":
            old_text = stdin()
        elif args.old_templates:
            old_text = Path(args.old_templates).read_text(encoding="utf-8")
        else:
            old_text = git(paths.ROOT, "show", f"HEAD:{paths.rel(paths.PATHS_JSON)}")
        table = placeholder_table(read_templates(old_text), paths.TEMPLATES)
        table |= dict(map(placeholder, args.placeholder))
        changed, warnings = relink(paths.ROOT, table, site_pages(), write=not args.check)
    except RelinkError as e:
        print(f"relink: {e}", file=sys.stderr)
        return 2
    for w in warnings:
        print(f"warning: {w}", file=sys.stderr)
    for f in changed:
        print(f)
    return 1 if args.check and changed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
