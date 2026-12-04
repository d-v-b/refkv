"""The cross-format blocks the documentation site renders (blocks.py)."""

import posixpath

import blocks
import paths
import profiles
import pytest

HUB = paths.rel(paths.ZARRIFY_HUB)
CONVENTIONS = paths.rel(paths.CONVENTIONS_HUB)
TIFF = paths.template("spec", "tiff")


def rel(target: str, page: str) -> str:
    """The relative link from the document at `page` to `target`, both paths of the repository."""
    return posixpath.relpath(target, posixpath.dirname(page))


def test_every_document_renders():
    """Every block of every document has a renderer, which renders it over the registry, and no
    document commits what the site renders in its place."""
    assert blocks.check() == []
    entries = profiles.load()
    for path, text in profiles.documents().items():
        for m in blocks.BLOCK.finditer(text):
            make = blocks.renderer(m.group(2))
            assert make is not None, path
            assert m.group(3) != make(entries, blocks.linker(path)), path


def test_the_shared_types_keep_their_anchors():
    """The shared-types block lists every shared type a document states, in its section 1 (the
    CMO's) or its general rules, under its anchor."""
    shown = blocks.shared_types(profiles.load(), blocks.linker(CONVENTIONS))
    for anchor in ("type-conventionmetadata", "type-arraydocument", "table-source", "type-integer"):
        assert f'<a id="{anchor}"></a>' in shown, anchor
    assert f"{rel(paths.template('spec', 'czi'), CONVENTIONS)}#1-declaration" in shown


def test_blocks_render_from_where_they_are():
    """A block's links are made from the page it is rendered on, a page's own included text's are
    rebased, and links in code stay as they are."""
    entries = profiles.load()
    doc = "Before.\n\n<!-- profiles:{} -->\nOn GitHub.\n<!-- /profiles -->\n\nAfter."
    for block, page, want in (
        ("spec-table", HUB, f"| [TIFF]({rel(TIFF, HUB)}#part-2-the-profile) | file |"),
        ("spec-table", "docs/a.md", f"| [TIFF]({rel(TIFF, 'docs/a.md')}#part-2-the-profile) | file |"),
        ("conventions-table", CONVENTIONS, "([§9](#9-dataset-layouts))"),
        ("conventions-table", "docs/a.md", f"([§9]({rel(CONVENTIONS, 'docs/a.md')}#9-dataset-layouts))"),
        ("beside-table", HUB, f"| TIFF file | [tiff.md §7.4]({rel(TIFF, HUB)}#74-several-files) |"),
        ("docs-table", "docs/zarrify/README.md",
         f"| [tiff]({rel(paths.template('docs', 'tiff') + '/README.md', 'docs/zarrify/README.md')}) |"),
        ("stored-arrays", "spec/stored-array.md", "### TIFF: stored arrays"),
        ("stored-arrays", "spec/stored-array.md", "([stored-array.md](stored-array.md))"),
        ("stored-arrays", "spec/stored-array.md", f"[the TIFF profile]({rel(TIFF, 'spec/stored-array.md')})"),
        ("source-metadata", "docs/zarrify/README.md",
         (f"- TIFF: [tiff.md §5]({rel(TIFF, 'docs/zarrify/README.md')}#5-source-metadata), and in short, [its README]("
          f"{rel(paths.template('docs', 'tiff') + '/README.md', 'docs/zarrify/README.md')}#source-metadata)")),
        ("descriptions", "docs/build.md",
         f"[tiff/description.json]({rel(paths.template('description', 'tiff'), 'docs/build.md')})"),
    ):
        out = blocks.render(doc.format(block), page, entries)
        assert want in out, (block, page)
        assert out.startswith(f"Before.\n\n<!-- profiles:{block} -->\n")
        assert out.endswith("\n<!-- /profiles -->\n\nAfter.")
        assert "On GitHub." not in out
    text = "[a](x.md) `[b](y.md)` [c]: z.md\n\n[d]: w.md#h\n\n```\n[e](v.md)\n```\n"
    want = "[a](X.MD) `[b](y.md)` [c]: z.md\n\n[d]: W.MD#H\n\n```\n[e](v.md)\n```\n"
    assert blocks.map_links(text, str.upper) == want


def test_an_unknown_block_is_an_error():
    with pytest.raises(ValueError, match="no renderer of the block 'nope'"):
        blocks.render("<!-- profiles:nope -->\nx\n<!-- /profiles -->", "spec/a.md", profiles.load())


def test_a_missing_heading_is_an_error():
    entries = profiles.load()
    tiff = next(e for e in entries if e["name"] == "tiff")
    tiff["store_run"] = {**tiff["store_run"], "section": "99-nowhere"}
    with pytest.raises(ValueError, match="no heading with the anchor '99-nowhere'"):
        blocks.beside_table(entries, blocks.linker(HUB))


def test_source_metadata_links_a_readme_that_has_the_section(tmp_path, monkeypatch):
    """A README with the section is linked; one without it, or none, is not."""
    monkeypatch.setattr(blocks, "ROOT", tmp_path)
    tiff = [e for e in profiles.load() if e["name"] == "tiff"]
    spec, readme = tmp_path / TIFF, tmp_path / paths.template("docs", "tiff") / "README.md"
    readme.parent.mkdir(parents=True)
    spec.write_text("## 5. Source metadata\n")
    item = f"- TIFF: [tiff.md §5]({TIFF}#5-source-metadata)"
    linked = f"{item}, and in short, [its README]({paths.template('docs', 'tiff')}/README.md#source-metadata)"
    for text, want in ((None, item), ("## Try it\n", item), ("## Source metadata\n", linked)):
        if text is not None:
            readme.write_text(text)
        assert blocks.source_metadata(tiff, blocks.linker("a.md")) == f"{want}.", text


def test_a_document_without_source_metadata_is_an_error(tmp_path, monkeypatch):
    spec = tmp_path / TIFF
    spec.parent.mkdir(parents=True)
    spec.write_text("## 12. Source metadata as JSON\n")
    monkeypatch.setattr(blocks, "ROOT", tmp_path)
    tiff = [e for e in profiles.load() if e["name"] == "tiff"]
    with pytest.raises(ValueError, match="has no section titled 'Source metadata'"):
        blocks.source_metadata(tiff, blocks.linker(HUB))


def test_a_block_no_document_marks_is_an_error():
    texts = profiles.documents()
    texts[HUB] = texts[HUB].replace("<!-- profiles:spec-table -->\n", "")
    assert blocks.check(texts) == ["no document marks the block 'spec-table'"]
