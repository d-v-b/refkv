"""refkv's documentation site: Sphinx, reading Markdown with MyST (`just docs`, which runs
`sphinx-build -c docs-site . docs-site/_build`).

The site renders the repository's Markdown where it is, at the same paths: README.md, docs/ and
spec/, and each format's files of the kinds `RENDERED` names (`include_patterns`), so that every
relative link between them, and every link to a section's heading (spec/tools/sections.py), works
on the site as it does on GitHub: MyST gives each heading the anchor GitHub gives it. A page that
moves leaves a page at its old path that sends the reader on, anchor and all (`MOVED`). As Sphinx
reads each document (`read`, on its `source-read` event), it:

- renders the document's cross-format blocks (`<!-- profiles:<block> -->`) from the profile
  registry (formats/<name>/profile.json) and each format's own files (spec/tools/blocks.py),
  so that no list of formats is committed;
- points a link to a file the site does not render (code, a schema, a directory with no README)
  at that file on GitHub, and leaves a link to a path that does not exist for MyST to report
  (but in a record of a past state, and a format's changelog pointer before its first change);
- adds the navigation (`toctree`): the README lists the guides (docs/*.md), the specification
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
from pathlib import Path
from typing import Any

from sphinx.application import Sphinx
from sphinx.errors import ExtensionError

# tools/, then spec/tools/, on the path
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import paths

sys.path.insert(0, str(paths.SPEC_TOOLS))
import blocks  # spec/tools, put on the path above
import profiles
import sections

ROOT = paths.ROOT
REPO = "https://github.com/d-v-b/refkv"
# an HTML anchor, as the documents mark a definition in a paragraph (spec/tools/sections.py reads them)
ANCHOR = re.compile(r"""<a\s+(?:id|name)=["']([^"']+)["']>\s*</a>""")

project = "refkv"
author = "the refkv authors"
copyright = "the refkv authors"  # noqa: A001 (Sphinx's name)
# githubpages: the .nojekyll file, so that GitHub Pages, serving the gh-pages branch, serves _static/
extensions = ["myst_parser", "sphinx.ext.githubpages"]
source_suffix = {".md": "markdown"}
root_doc = "README"
# Each format's files the site renders, wherever tools/paths.py puts them: a kind's file, or the
# Markdown below a kind's directory matching the pattern. A format's other files (its plans, its
# fixtures' READMEs) are not pages; a link to one goes to GitHub (`page`).
RENDERED = {"spec": "", "stored_arrays": "", "docs": "/**.md", "changes": "/*.md"}
# the Markdown the site renders: the README, every document of docs/ and spec/, and each format's
# files of the kinds above
include_patterns = ["README.md", f"{paths.rel(paths.DOCS)}/**.md", f"{paths.rel(paths.SPEC)}/**.md",
                    *(paths.template(kind, "*") + below for kind, below in RENDERED.items())]
exclude_patterns = [f"{paths.rel(paths.DOCS_SITE)}/_build"]
# anchors on headings of every level, as GitHub's, for `file.md#anchor` links
myst_heading_anchors = 6
# `[]{#name}`: the target an HTML anchor of the documents becomes (`page`)
myst_enable_extensions = ["strikethrough", "attrs_inline"]
# the records of past states and each format's changelog are linked to, not in the navigation;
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
    which its changelog pointer names all the same (spec/tools/changelog.py)."""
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
        # a path that does not exist stays as it is, which MyST reports, but in a record of a past
        # state, whose links cite the documents as they were and which sections.py does not check,
        # and a format's changelog pointer before its first change (spec/tools/changelog.py)
        if not (ROOT / path).exists() and not sections.excluded(here) and not pending_changes(path):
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
# `{message}` are HTML, `{script}` the URL and the fragment as JavaScript strings (`redirect`).
REDIRECT = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>{title}</title>
<link rel="canonical" href="{href}">
<script>location.replace({script});</script>
<noscript><meta http-equiv="refresh" content="0; url={href}"></noscript>
</head>
<body><p>{message} <a href="{href}">{href}</a>.</p></body>
</html>
"""


def redirect(out: Path, page: str, target: str, title: str, message: str) -> None:
    """Write `page` (a path of the site, ending in .html) to the site's output `out`: a redirect to
    `target`, an absolute URL or a path of the site, either with a fragment or none."""
    base, hash_, fragment = target.partition("#")
    if not URL.match(target):
        base = posixpath.relpath(base, posixpath.dirname(page) or ".")
        target = base + hash_ + fragment
    script = f"{js(base)} + (location.hash || {js(hash_ + fragment)})"
    path = out / page
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(REDIRECT.format(title=title, message=message, href=html.escape(target), script=script),
                    encoding="utf-8")


def js(text: str) -> str:
    """`text` as a JavaScript string in an HTML <script>."""
    return json.dumps(text).replace("</", "<\\/")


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
MOVED = paths.DOCS_SITE / "moved.json"
URL = re.compile(r"[a-z][a-z0-9+.-]*://", re.IGNORECASE)


def moved() -> dict[str, str]:
    """`MOVED`'s entries."""
    entries = json.loads(MOVED.read_text(encoding="utf-8"))
    if not isinstance(entries, dict) or not all(isinstance(v, str) for v in entries.values()):
        raise ExtensionError(f"{paths.rel(MOVED)}: not an object of strings")
    return entries


def publish_moved(app: Sphinx, exception: Exception | None) -> None:
    """Write a page at each old page's path of `MOVED` that sends its reader to the new one, or fail
    the build: on an old page that is not a normal path, is given twice or is a page of the site (a
    document, one Sphinx makes, a convention's or an extra file), or a new one that is not a page."""
    if exception is not None or app.builder.format != "html":
        return
    made = {"genindex", "search"} | {index[0] for index in getattr(app.builder, "domain_indices", [])}
    taken = (set(app.env.found_docs) | made | {convention_page(n) for n in conventions()}
             | {p.relative_to(DOCS_EXTRA).with_suffix("").as_posix() for p in DOCS_EXTRA.rglob("*.html")})
    errors = []
    for key, new in moved().items():
        old = docname_of(key)
        base, hash_, fragment = new.partition("#")
        if (not old or old.startswith("/") or "#" in old or posixpath.normpath(old) != old
                or old.split("/")[0] == ".." or old in taken):
            errors.append(f"{key}: not a free page of the site")
            continue
        taken.add(old)
        if not URL.match(new) and docname_of(base) not in app.env.found_docs:
            errors.append(f"{key}: its new page {base} is not a page of the site")
        else:
            target = new if URL.match(new) else f"{docname_of(base)}.html{hash_}{fragment}"
            redirect(Path(app.outdir), f"{old}.html", target, "refkv: page moved", "This page moved to")
    if errors:
        raise ExtensionError(f"{paths.rel(MOVED)}: " + "; ".join(errors))


def setup(app: Sphinx) -> dict[str, bool]:
    app.connect("source-read", read)
    app.connect("build-finished", publish_conventions)
    app.connect("build-finished", publish_moved)
    return {"parallel_read_safe": True}
