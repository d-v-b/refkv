"""refkv's documentation site: Sphinx, reading Markdown with MyST (`just docs`, which runs
`sphinx-build -c docs-site . docs-site/_build`).

The site renders the repository's Markdown where it is, at the same paths: README.md, docs/ and
spec/, and each format's files of the kinds tools/paths.py's `RENDERED` names (`include_patterns`),
so that every relative link between them, and every link to a section's heading (tools/sections.py),
works on the site as it does on GitHub: MyST gives each heading the anchor GitHub gives it. A page that
moves leaves a page at its old path that sends the reader on, anchor and all (`MOVED`). As Sphinx
reads each document (`read`, on its `source-read` event), it:

- renders the document's cross-format blocks (`<!-- profiles:<block> -->`) from the profile
  registry (formats/<name>/profile.json) and each format's own files (tools/blocks.py),
  so that no list of formats is committed;
- points a link to a file the site does not render (code, a schema, a directory with no README)
  at that file on GitHub, and leaves a link to a path that does not exist for MyST to report
  (but a format's changelog pointer before its first change);
- adds the navigation (`toctree`): the README lists the guides (docs/*.md), the contributor guide
  (docs/contributing/*.md), the specification
  (spec/*.md and its bindings) and each entry of the registry's document; a format's document
  lists its user's README and its stored arrays.
"""

from __future__ import annotations

import html
import json
import posixpath
import re
import shutil
import sys
from html.parser import HTMLParser
from pathlib import Path
from typing import Any, override

# no stubs are installed for docutils, Sphinx's own dependency
from docutils import nodes  # pyrefly: ignore[untyped-import]
from docutils.core import publish_doctree  # pyrefly: ignore[untyped-import]
from myst_parser.parsers.docutils_ import Parser as MystParser
from sphinx.application import Sphinx
from sphinx.errors import ExtensionError

# tools/ on the path
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import blocks
import paths
import profiles
import relink
import sections

ROOT = paths.ROOT
REPO = "https://github.com/d-v-b/refkv"
# an HTML anchor, as the documents mark a definition in a paragraph (tools/sections.py reads them)
ANCHOR = re.compile(r"""<a\s+(?:id|name)=["']([^"']+)["']>\s*</a>""")

project = "refkv"
author = "the refkv authors"
copyright = "the refkv authors"  # noqa: A001 (Sphinx's name)
# githubpages: the .nojekyll file, so that GitHub Pages, serving the gh-pages branch, serves _static/
extensions = ["myst_parser", "sphinx.ext.githubpages"]
source_suffix = {".md": "markdown"}
root_doc = "README"
# the Markdown the site renders: the README, every document of docs/ and spec/, and each format's
# files of the kinds tools/paths.py's `RENDERED` names, wherever it puts them (a format's other files,
# its plans or its fixtures' READMEs, are not pages: a link to one goes to GitHub, `page`)
include_patterns = ["README.md", f"{paths.rel(paths.DOCS)}/**.md", f"{paths.rel(paths.SPEC)}/**.md",
                    *(paths.template(kind, "*") + below for kind, below in paths.RENDERED.items())]
exclude_patterns = [f"{paths.rel(paths.DOCS_SITE)}/_build"]
# anchors on headings of every level, as GitHub's, for `file.md#anchor` links
myst_heading_anchors = 6
# `[]{#name}`: the target an HTML anchor of the documents becomes (`page`)
myst_enable_extensions = ["strikethrough", "attrs_inline"]
# each format's changelog is linked to, not in the navigation;
# a link to a heading that does not exist stays a warning, which `just docs` (-W) fails on
# a JSON example that elides with "..." is not JSON, and stays unhighlighted
suppress_warnings = ["toc.not_included", "misc.highlighting_failure"]

html_theme = "furo"
html_title = "refkv"
html_baseurl = "https://d-v-b.github.io/refkv/"
# index.html, which sends the site's root to its root document, README.html
DOCS_EXTRA = paths.DOCS_SITE / "extra"
html_extra_path = [str(DOCS_EXTRA)]
html_theme_options = {
    # the pages are the repository's own files at their own paths: GitHub's editor is at the same path
    "source_repository": f"{REPO}/",
    "source_branch": "main",
    "source_directory": "",
}


def github(path: str, anchor: str) -> str:
    """The URL of a path of the repository on GitHub's main branch."""
    if path == ".":
        return REPO
    kind = "tree" if (ROOT / path).is_dir() else "blob"
    return f"{REPO}/{kind}/main/{path}{anchor}"


def pending_changes(path: str) -> bool:
    """Whether `path` is the changes directory of a format's document that records no change yet,
    which its changelog pointer names all the same (tools/changelog.py)."""
    found = paths.owner(path, ("changes",))
    return found is not None and path == paths.template("changes", found[1]) and paths.of(found[1]).spec.is_file()


def documents(pattern: str) -> list[str]:
    """The documents matching `pattern`, as docnames, a directory's README first."""
    paths = [p.relative_to(ROOT).with_suffix("").as_posix() for p in ROOT.glob(pattern)]
    return sorted(paths, key=lambda p: (posixpath.basename(p) != "README", p))


def docname_of(path: str) -> str:
    """The docname of the document at `path`, a path of the repository."""
    return path.removesuffix(".md")


def toctree(caption: str | None, docnames: list[str]) -> str:
    """A hidden toctree of these documents (absolute docnames)."""
    options = ":hidden:\n" + (f":caption: {caption}\n" if caption else "")
    entries = "".join(f"/{d}\n" for d in docnames)
    return f"\n\n```{{toctree}}\n{options}\n{entries}```\n"


def navigation(docname: str, entries: list[dict[str, Any]]) -> str:
    """The toctrees of a document: the README's sections, and a format document's own files."""
    if docname == root_doc:
        formats = [docname_of(paths.template("spec", e["name"])) for e in entries]
        spec = paths.rel(paths.SPEC)
        return (toctree("Guides", documents(f"{paths.rel(paths.DOCS)}/*.md"))
                + toctree("Contributing", documents(f"{paths.rel(paths.CONTRIBUTING)}/*.md"))
                + toctree("Specification", documents(f"{spec}/*.md") + documents(f"{spec}/bindings/*.md"))
                + toctree("Formats", formats))
    for e in entries:
        if docname == docname_of(paths.template("spec", e["name"])):
            own = [f"{paths.template('docs', e['name'])}/README",
                   docname_of(paths.template("stored_arrays", e["name"]))]
            return toctree(None, [d for d in own if (ROOT / f"{d}.md").is_file()])
    return ""


def page(text: str, here: str, docname: str, sources: set[str]) -> str:
    """The document at `here` as the site renders it: its blocks rendered, its links to files the site
    does not render made GitHub's, and its navigation added."""
    entries = profiles.load()
    link = blocks.linker(here)

    def fix(target: str) -> str:
        if not blocks.is_relative(target):
            return target
        path, hash_, anchor = blocks.resolve(target, here).partition("#")
        if path in sources or path.startswith(".."):
            return target
        # a path that does not exist stays as it is, which MyST reports, but a format's changelog
        # pointer before its first change (tools/changelog.py)
        if not (ROOT / path).exists() and not pending_changes(path):
            return target
        if f"{path}/README.md" in sources:
            return link(f"{path}/README.md{hash_}{anchor}")
        return github(path, hash_ + anchor)

    text = ANCHOR.sub(r"[]{#\1}", blocks.render(text, here, entries))
    return blocks.map_links(text, fix) + navigation(docname, entries)


def read(app: Sphinx, docname: str, source: list[str]) -> None:
    sources = {posixpath.normpath(app.env.doc2path(d, base=False).as_posix()) for d in app.env.found_docs}
    here = app.env.doc2path(docname, base=False).as_posix()
    source[0] = page(source[0], here, docname, sources)


# Each convention's document and schema in the repository, by the name the site publishes it under:
# `conventions/<name>/` (a redirect to the document's page) and `conventions/<name>/schema.json`
# (spec/conventions.md §1 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#1-conventions>).
# The names never change; when the files move, only these paths do.
def conventions() -> dict[str, tuple[str, Path]]:
    """Each convention the site publishes: its name, its document's docname, and its schema's path."""
    out = {e["name"]: (docname_of(paths.template("spec", e["name"])), paths.of(e["name"]).schema)
           for e in profiles.load()}
    if "provenance" in out:
        raise ExtensionError("a profile named provenance would share its published name with the provenance convention")
    out["provenance"] = (paths.rel(paths.PROVENANCE), paths.PROVENANCE / "schema.json")
    return out


# A page that sends its reader to `href` (relative to the page, or absolute), keeping the fragment
# of the URL it was reached by, else `href`'s own: a meta refresh alone would lose it. `{title}` and
# `{message}` are HTML, `{script}` JavaScript that sends the reader on (`redirect`).
REDIRECT = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{title}</title>
<link rel="canonical" href="{href}">
<script>{script}</script>
<noscript><meta http-equiv="refresh" content="0; url={href}"></noscript>
</head>
<body><p>{message} <a href="{href}">{href}</a>.</p></body>
</html>
"""


def redirect(out: Path, page: str, target: str, title: str, message: str,
             fallback: tuple[str, list[str], dict[str, str]] | None = None) -> None:
    """Write `page` (a path of the site, ending in .html) to the site's output `out`: a redirect to
    `target`, an absolute URL or a path of the site, either with a fragment or none, keeping the
    reader's fragment. With `fallback`, (a URL or a path of the site, with no fragment, the
    fragments `target` keeps, and fragments to rename), a reader's fragment that is not one of
    those goes to the fallback instead, renamed if it is one to rename, else unchanged (the page
    without a script goes to `target`)."""
    base, hash_, fragment = target.partition("#")
    if not URL.match(target):
        base = posixpath.relpath(base, posixpath.dirname(page) or ".")
        target = base + hash_ + fragment
    script = f"location.replace({js(base)} + (location.hash || {js(hash_ + fragment)}));"
    if fallback is not None:
        other, kept, rename = fallback
        if not URL.match(other):
            other = posixpath.relpath(other, posixpath.dirname(page) or ".")
        script = ("var h = location.hash, id = h.slice(1);\n"
                  "try { id = decodeURIComponent(id); } catch (e) {}\n")
        to_other = "h"
        if rename:
            script += f"var r = {js(rename)};\n"
            to_other = '(Object.prototype.hasOwnProperty.call(r, id) ? "#" + r[id] : h)'
        script += (f"location.replace(!h || {js(kept)}.indexOf(id) >= 0 ? {js(base)} + (h || {js(hash_ + fragment)})"
                   f" : {js(other)} + {to_other});")
    path = out / page
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(REDIRECT.format(title=title, message=message, href=html.escape(target), script=script),
                    encoding="utf-8")


def js(value: str | list[str] | dict[str, str]) -> str:
    """`value`, a string, a list of them or an object of them, as JavaScript in an HTML <script>."""
    return json.dumps(value).replace("</", "<\\/")


class Ids(HTMLParser):
    """The `id`s of an HTML page's elements: the fragments a link to it may name."""

    def __init__(self) -> None:
        super().__init__()
        self.ids: set[str] = set()

    @override
    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        self.ids.update(v for k, v in attrs if k == "id" and v)


def ids(page: Path) -> list[str]:
    """The `id`s of the HTML page `page`, sorted."""
    parser = Ids()
    parser.feed(page.read_text(encoding="utf-8"))
    parser.close()
    return sorted(parser.ids)


def publish_conventions(app: Sphinx, exception: Exception | None) -> None:
    """Serve every convention under the names a version-0 CMO gives it, or fail the build:
    `conventions/<name>/`, a page that redirects to the convention's document, and
    `conventions/<name>/schema.json`, a copy of its JSON Schema. Every format's names are served
    whatever its current version, since the archives written at version 0 name them for good, and
    they match `profiles.cmo`, the CMO refkv writes."""
    if exception is not None or app.builder.format != "html":
        return
    out = Path(app.outdir)
    missing = []
    for name, (docname, schema) in conventions().items():
        page = out / f"{docname}.html"
        if not page.is_file() or not schema.is_file():
            missing.append(name)
            continue
        redirect(out, f"{convention_page(name)}.html", f"{docname}.html", f"refkv convention {html.escape(name)}",
                 f"The refkv convention <code>{html.escape(name)}</code> is specified at")
        shutil.copyfile(schema, out / "conventions" / name / "schema.json")
    for e in profiles.load():
        cmo = profiles.cmo({**e, "version": 0})
        for url in (str(cmo["spec_url"]), str(cmo["schema_url"])):
            served = out / url.removeprefix(profiles.SITE + "/")
            if not (served / "index.html" if url.endswith("/") else served).is_file():
                missing.append(url)
    if missing:
        raise ExtensionError(f"the site does not serve these conventions or CMO URLs: {', '.join(missing)}")


def convention_page(name: str) -> str:
    """The page of the site, with no suffix, that `publish_conventions` serves for a convention."""
    return f"conventions/{name}/index"


# The pages that moved: each old page's docname (or its Markdown's path) and where it went, a
# docname (or path) of the site or an absolute URL, either with a #fragment. A move adds its pages
# here, so that a link to an old page, a section of it included, still finds it (`publish_moved`).
# A page whose sections went two ways, some to a page of the site and the rest elsewhere (a log
# whose old entries are kept at a tag), names both: {"to": <a page of the site>, "else": <a URL or
# page, with no fragment>}. A link with no fragment, or one the built page `to` has an `id` for,
# goes to `to`; any other goes to `else`, with its fragment: a GitHub page there finds a heading by
# GitHub's anchor, which the site gave each heading too, but not by the site's other id for it (the
# `¶` link's, docutils', which differs where the heading has dots or dashes), so where `else` is a
# Markdown file of the repository at a tag, the entry's `anchors` maps each heading's docutils id
# there to its GitHub anchor, where they differ, and any other fragment goes unchanged. A file at a tag
# never changes, so its map is committed with the entry, written once by `renamed` (whose test checks
# it against the tag where the clone has it), and the build reads no tag: CI builds the site from a
# clone without them.
MOVED = paths.DOCS_SITE / "moved.json"
URL = re.compile(r"[a-z][a-z0-9+.-]*://", re.IGNORECASE)


def moved() -> dict[str, Any]:
    """`MOVED`'s entries: each a page, or two with, optionally, `anchors` (`relink.is_redirect`)."""
    entries = json.loads(MOVED.read_text(encoding="utf-8"))
    if not isinstance(entries, dict) or not all(relink.is_redirect(v) for v in entries.values()):
        raise ExtensionError(f'{paths.rel(MOVED)}: not an object of strings and of {{"to", "else"}} strings '
                             'with, optionally, "anchors", an object of strings')
    return entries


def renamed(url: str) -> dict[str, str] | None:
    """For a URL of a Markdown file of the repository at a tag (`<REPO>/blob/<tag>/<path>`, a tag
    of any number of `/`-separated parts), each heading's id on a page of the site (the `¶` link's,
    which a link to the heading on the site names too) and its anchor on GitHub, where they differ:
    an entry's `anchors` of `MOVED`. None where this clone has no tag the URL names (a clone made
    without its tags), and none for a URL of no Markdown file at a tag. MyST, parsing the file as the site
    does, gives both, so that neither is computed here: a section's first id, docutils' (`id<n>` for
    a repeated title, as Sphinx's), and its `slug`, GitHub's. The build does not call it: it reads
    the committed map."""
    if not url.startswith(f"{REPO}/blob/"):
        return {}
    parts = url.removeprefix(f"{REPO}/blob/").split("/")
    for i in range(1, len(parts)):
        tag, doc = "/".join(parts[:i]), "/".join(parts[i:])
        if not sections.tagged(tag):
            continue
        text = sections.tagged_text(tag, doc) if doc.endswith(".md") else None
        if text is None:
            return {}  # no such file at the tag: `sections.py check` reports a link to it
        doctree = publish_doctree(text, parser=MystParser(), settings_overrides={
            "myst_heading_anchors": myst_heading_anchors, "myst_enable_extensions": myst_enable_extensions,
            "auto_id_prefix": "id", "report_level": 5, "halt_level": 5, "warning_stream": False})
        return {section["ids"][0]: section["slug"] for section in doctree.findall(nodes.section)
                if section["ids"] and section.get("slug") and section["ids"][0] != section["slug"]}
    return None


def publish_moved(app: Sphinx, exception: Exception | None) -> None:
    """Write a page at each old page's path of `MOVED` that sends its reader to the new one, or fail
    the build: on an old page that is not a normal path, is given twice or is a page of the site (a
    document, one Sphinx makes, a convention's or an extra file), or a new one that is not a page
    (and of an entry that names two, a `to` that is not a page of the site, or an `else` that is
    not a page or has a fragment). An entry that names two keeps, for `to`, the `id`s of its built
    page, read here, so that no list of them is kept by hand."""
    if exception is not None or app.builder.format != "html":
        return
    made = {"genindex", "search"} | {index[0] for index in getattr(app.builder, "domain_indices", [])}
    taken = (set(app.env.found_docs) | made | {convention_page(n) for n in conventions()}
             | {p.relative_to(DOCS_EXTRA).with_suffix("").as_posix() for p in DOCS_EXTRA.rglob("*.html")})
    out = Path(app.outdir)
    errors = []
    for key, value in moved().items():
        old = docname_of(key)
        new = value if isinstance(value, str) else value["to"]
        base, hash_, fragment = new.partition("#")
        if (not old or old.startswith("/") or "#" in old or posixpath.normpath(old) != old
                or old.split("/")[0] == ".." or old in taken):
            errors.append(f"{key}: not a free page of the site")
            continue
        taken.add(old)
        if (URL.match(new) and isinstance(value, dict)) or (
                not URL.match(new) and docname_of(base) not in app.env.found_docs):
            errors.append(f"{key}: its new page {base} is not a page of the site")
            continue
        target = new if URL.match(new) else f"{docname_of(base)}.html{hash_}{fragment}"
        fallback = None
        if isinstance(value, dict):
            other = value["else"]
            if "#" in other:
                errors.append(f"{key}: its other page {other} has a fragment, where the reader's goes")
                continue
            if not URL.match(other) and docname_of(other) not in app.env.found_docs:
                errors.append(f"{key}: its other page {other} is not a page of the site")
                continue
            fallback = (other if URL.match(other) else f"{docname_of(other)}.html",
                        ids(out / f"{docname_of(base)}.html"), value.get("anchors", {}))
        redirect(out, f"{old}.html", target, "refkv: page moved", "This page moved to", fallback)
    if errors:
        raise ExtensionError(f"{paths.rel(MOVED)}: " + "; ".join(errors))


def setup(app: Sphinx) -> dict[str, bool]:
    app.connect("source-read", read)
    app.connect("build-finished", publish_conventions)
    app.connect("build-finished", publish_moved)
    return {"parallel_read_safe": True}
