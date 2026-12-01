"""The documentation site's redirects (docs-site/conf.py's `redirect` and `publish_moved`)."""

import importlib.util
import json
import re
import shutil
import subprocess
from pathlib import Path
from types import ModuleType, SimpleNamespace

import paths
import pytest
from sphinx.errors import ExtensionError


def load_conf() -> ModuleType:
    spec = importlib.util.spec_from_file_location("docs_site_conf", paths.DOCS_SITE / "conf.py")
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


conf = load_conf()


def sent_to(page: Path) -> tuple[str, str]:
    """A redirect page's href, and the argument of its `location.replace`."""
    text = page.read_text(encoding="utf-8")
    href = re.search(r'<link rel="canonical" href="([^"]*)">', text)
    script = re.search(r"location\.replace\((.*)\);", text)
    assert href is not None
    assert script is not None
    return href.group(1), script.group(1)


def app(out: Path, found: set[str]) -> SimpleNamespace:
    return SimpleNamespace(builder=SimpleNamespace(format="html"), env=SimpleNamespace(found_docs=found),
                           outdir=str(out))


def test_redirects(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    # a page of the site with a fragment, and with none, from a page in a directory; an absolute URL
    monkeypatch.setattr(conf, "moved", lambda: {"a/old.md": "b/new#sec", "a/c/old2": "top", "x": "https://e.org/p#q"})
    conf.publish_moved(app(tmp_path, {"b/new", "top"}), None)
    assert sent_to(tmp_path / "a" / "old.html") == ("../b/new.html#sec", '"../b/new.html" + (location.hash || "#sec")')
    assert sent_to(tmp_path / "a" / "c" / "old2.html") == ("../../top.html", '"../../top.html" + (location.hash || "")')
    assert sent_to(tmp_path / "x.html") == ("https://e.org/p#q", '"https://e.org/p" + (location.hash || "#q")')


def script(page: Path) -> str:
    """A redirect page's script."""
    m = re.search(r"<script>(.*)</script>", page.read_text(encoding="utf-8"), re.DOTALL)
    assert m is not None
    return m.group(1)


def test_a_redirect_to_two_pages(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    # the page `to` keeps the fragments its built page has an id for, read from its HTML; the rest go to `else`,
    # an absolute URL or a page of the site
    (tmp_path / "b").mkdir()
    (tmp_path / "b" / "new.html").write_text('<section id="kept"><h1>K</h1><span id="caf\u00e9"></span></section>'
                                             '<p id="">x</p><br id="also"/>', encoding="utf-8")
    monkeypatch.setattr(conf, "moved", lambda: {"a/old": {"to": "b/new", "else": "https://e.org/log.md"},
                                                "a/c/old2": {"to": "b/new#kept", "else": "top"}})
    conf.publish_moved(app(tmp_path, {"b/new", "top"}), None)
    old, old2 = tmp_path / "a" / "old.html", tmp_path / "a" / "c" / "old2.html"
    assert sent_to(old)[0] == "../b/new.html"  # without a script, the page `to`
    assert sent_to(old2)[0] == "../../b/new.html#kept"
    kept = json.dumps(["also", "caf\u00e9", "kept"])
    assert script(old) == ('var h = location.hash, id = h.slice(1);\n'
                           'try { id = decodeURIComponent(id); } catch (e) {}\n'
                           f'location.replace(!h || {kept}.indexOf(id) >= 0 ? "../b/new.html" + (h || "")'
                           ' : "https://e.org/log.md" + h);')
    node = shutil.which("node")
    if node is None:
        return
    for page, hash_, want in [(old, "", "../b/new.html"), (old, "#kept", "../b/new.html#kept"),
                              (old, "#caf%C3%A9", "../b/new.html#caf%C3%A9"), (old, "#gone", "https://e.org/log.md#gone"),
                              (old, "#%E0", "https://e.org/log.md#%E0"),
                              (old2, "", "../../b/new.html#kept"), (old2, "#also", "../../b/new.html#also"),
                              (old2, "#gone", "../../top.html#gone")]:
        run = f"var location = {{hash: {json.dumps(hash_)}, replace: (u) => console.log(u)}};\n{script(page)}"
        assert subprocess.run([node, "-e", run], check=True, capture_output=True, text=True).stdout == want + "\n"


LOG = """# Log

## Revision 8.1: credit for prior work (editorial)

## Round 2 (spec r2 → r3)

## Revision 8.2: x

## Revision 8.2: x

## Round 1 (spec r1 → r2)

## Plain

```
## Not a heading
```

## Round 1 (spec r1 → r2)

## `snake_case` and [a link](x.md)

## Round-1 spec-r1-r2
"""


def test_the_anchors_of_a_file_at_a_tag(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    # `renamed`, which writes an entry's `anchors`: for a Markdown file at a tag (of two parts), each heading's
    # docutils id and its GitHub anchor, where they differ; None where the clone lacks the tag
    repo = tmp_path / "repo"
    repo.mkdir()
    (repo / "d").mkdir()
    (repo / "d" / "log.md").write_text(LOG, encoding="utf-8")
    git = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false",
           "-c", "tag.gpgsign=false"]
    for args in (["init", "-q"], ["add", "d/log.md"], ["commit", "-q", "-m", "log"], ["tag", "history/t-r1"]):
        subprocess.run([*git, *args], cwd=repo, check=True, capture_output=True)
    monkeypatch.setattr(conf.sections, "ROOT", repo)
    # a repeated title's id is Sphinx's `id<n>`; Round 1's, `round-1-spec-r1-r2`, the first to take it, is
    # Round 1's though it is the last heading's GitHub anchor (whose id is then `id3`)
    assert conf.renamed(f"{conf.REPO}/blob/history/t-r1/d/log.md") == ANCHORS
    assert conf.renamed(f"{conf.REPO}/blob/history/t-r9/d/log.md") is None
    for url in (f"{conf.REPO}/blob/history/t-r1/d/gone.md", "https://e.org/log.md", "top"):
        assert conf.renamed(url) == {}


D81, G81 = "revision-8-1-credit-for-prior-work-editorial", "revision-81-credit-for-prior-work-editorial"
ANCHORS = {D81: G81, "round-2-spec-r2-r3": "round-2-spec-r2--r3", "revision-8-2-x": "revision-82-x",
           "id1": "revision-82-x-1", "round-1-spec-r1-r2": "round-1-spec-r1--r2", "id2": "round-1-spec-r1--r2-1",
           "id3": "round-1-spec-r1-r2", "snake-case-and-a-link": "snake_case-and-a-link"}


def test_a_redirect_to_a_file_at_a_tag(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    # `else`, a file at a tag: a fragment that its entry's `anchors` names becomes that anchor; any other, or every
    # one where the entry has none, goes unchanged. The build reads no tag: here there is no repository at all
    monkeypatch.setattr(conf.sections, "ROOT", tmp_path / "none")
    at_tag = f"{conf.REPO}/blob/history/t-r1/d/log.md"
    (tmp_path / "new.html").write_text('<section id="kept"></section>', encoding="utf-8")
    monkeypatch.setattr(conf, "moved", lambda: {"old": {"to": "new", "else": at_tag, "anchors": ANCHORS},
                                                "old2": {"to": "new", "else": at_tag}})
    conf.publish_moved(app(tmp_path, {"new"}), None)
    assert "var r" not in script(tmp_path / "old2.html")
    node = shutil.which("node")
    if node is None:
        return
    for page, hash_, want in [
            ("old", "", "new.html"), ("old", "#kept", "new.html#kept"),
            ("old", f"#{D81}", f"{at_tag}#{G81}"),
            ("old", "#round-2-spec-r2-r3", f"{at_tag}#round-2-spec-r2--r3"),
            ("old", "#round-1-spec-r1-r2", f"{at_tag}#round-1-spec-r1--r2"),
            ("old", "#round%2D2-spec-r2-r3", f"{at_tag}#round-2-spec-r2--r3"),
            ("old", "#id2", f"{at_tag}#round-1-spec-r1--r2-1"),
            ("old", f"#{G81}", f"{at_tag}#{G81}"),
            ("old", "#plain", f"{at_tag}#plain"), ("old", "#constructor", f"{at_tag}#constructor"),
            ("old2", f"#{D81}", f"{at_tag}#{D81}")]:
        run = f"var location = {{hash: {json.dumps(hash_)}, replace: (u) => console.log(u)}};\n"
        run += script(tmp_path / f"{page}.html")
        assert subprocess.run([node, "-e", run], check=True, capture_output=True, text=True).stdout == want + "\n"


def test_the_committed_anchors():
    # each entry's committed `anchors` is what `renamed` makes of its `else`, checked where this clone has the tag
    absent = []
    for key, value in conf.moved().items():
        if isinstance(value, str):
            continue
        want = conf.renamed(value["else"])
        if want is None:
            absent.append(key)
            continue
        assert value.get("anchors", {}) == want, key
    if absent:
        pytest.skip(f"this clone has no tag that the `else` of {', '.join(absent)} names: fetch the tags")


def test_a_redirect_to_two_pages_whose_page_is_a_url(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    monkeypatch.setattr(conf, "moved", lambda: {"old": {"to": "https://e.org/p", "else": "top"}})
    with pytest.raises(ExtensionError, match=re.escape("its new page https://e.org/p is not a page of the site")):
        conf.publish_moved(app(tmp_path, {"top"}), None)


def test_a_redirect_to_two_pages_whose_other_has_a_fragment(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    (tmp_path / "top.html").write_text("", encoding="utf-8")
    monkeypatch.setattr(conf, "moved", lambda: {"old": {"to": "top", "else": "https://e.org/p#x"}})
    with pytest.raises(ExtensionError, match=re.escape("its other page https://e.org/p#x has a fragment")):
        conf.publish_moved(app(tmp_path, {"top"}), None)


def test_a_redirect_to_two_pages_whose_other_is_not_on_the_site(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    (tmp_path / "top.html").write_text("", encoding="utf-8")
    monkeypatch.setattr(conf, "moved", lambda: {"old": {"to": "top", "else": "gone"}})
    with pytest.raises(ExtensionError, match="its other page gone is not a page of the site"):
        conf.publish_moved(app(tmp_path, {"top"}), None)


@pytest.mark.parametrize("entry", [
    3, {"to": "top"}, {"to": "top", "else": "x", "also": "y"}, {"to": 1, "else": "x"}, {"anchors": {}, "else": "x"},
    {"to": "top", "else": "x", "anchors": 3}, {"to": "top", "else": "x", "anchors": ["a"]},
    {"to": "top", "else": "x", "anchors": {"a": 1}}, {"to": "top", "else": "x", "anchors": {"": "b"}}])
def test_an_entry_that_is_no_redirect(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, entry: object):
    (tmp_path / "moved.json").write_text(json.dumps({"old": entry}), encoding="utf-8")
    monkeypatch.setattr(conf, "MOVED", tmp_path / "moved.json")
    monkeypatch.setattr(conf.paths, "rel", lambda path: path.name)
    with pytest.raises(ExtensionError, match="not an object of strings"):
        conf.moved()


@pytest.mark.parametrize("old", ["top", "./top", "search", "a/../top", "dir/"])
def test_a_moved_page_that_is_taken(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, old: str):
    monkeypatch.setattr(conf, "moved", lambda: {old: "top"})
    with pytest.raises(ExtensionError, match="not a free page of the site"):
        conf.publish_moved(app(tmp_path, {"top"}), None)


def test_a_new_page_not_on_the_site(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    monkeypatch.setattr(conf, "moved", lambda: {"old": "gone#x"})
    with pytest.raises(ExtensionError, match="its new page gone is not a page of the site"):
        conf.publish_moved(app(tmp_path, {"top"}), None)
