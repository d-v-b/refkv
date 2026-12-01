"""The documentation site's redirects (docs-site/conf.py's `redirect` and `publish_moved`)."""

import importlib.util
import re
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


@pytest.mark.parametrize("old", ["top", "./top", "search", "a/../top", "dir/"])
def test_a_moved_page_that_is_taken(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, old: str):
    monkeypatch.setattr(conf, "moved", lambda: {old: "top"})
    with pytest.raises(ExtensionError, match="not a free page of the site"):
        conf.publish_moved(app(tmp_path, {"top"}), None)


def test_a_new_page_not_on_the_site(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    monkeypatch.setattr(conf, "moved", lambda: {"old": "gone#x"})
    with pytest.raises(ExtensionError, match="its new page gone is not a page of the site"):
        conf.publish_moved(app(tmp_path, {"top"}), None)
