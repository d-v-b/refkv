import json
import subprocess
from pathlib import Path

import paths
import pytest
import relink

# a repository's files before the moves; its paths are made up, so that a real move does not rewrite them (a URL
# of the repository is split across two literals, so that the link check does not read it)
BEFORE: dict[str, str | bytes] = {
    "README.md": (
        "# Top\n\n"
        '[m](notes/mrc.md#a) [d](notes/mrc-dataset.md) [dir](data/) [b](data/b.txt "title")\n'
        "See `notes/mrc.md`, notes/mrc-dataset.md, notes/mrc.md.orig, x/notes/mrc.md and notes/mrc.md.\n"
        "<https://github.com/d-v-b/refkv/blob/main/" "notes/mrc.md#a> https://github.com/d-v-b/refkv/tree/main/data/\n"
        "https://github.com/d-v-b/refkv/blob/v1/notes/mrc.md\n"
        "Each document: notes/<p>.md, and its data: data/<p>/.\n\n"
        "```text\ndata/b.txt\n```\n\n"
        "[ref]: notes/mrc.md#b\n"
    ),
    "notes/mrc.md": (
        "# MRC\n\n"
        "[d](mrc-dataset.md#top) [r](../README.md) [s](sub/x.txt?raw=1#L2) [self](#a) [me](mrc.md#a) "
        "[gone](nothing.md)\n\n## a\n"
    ),
    "notes/mrc-dataset.md": "[m](mrc.md) [e](https://example.com/notes/mrc.md)\n",
    "notes/sub/x.txt": "x\n",
    "notes/plan.md": "plan\n",  # a document the site does not render
    "tool.py": (
        '"""Usage: python tool.py notes/mrc.md\n\n'
        'Reads data/b.txt and notes/{p}.md; see https://github.com/d-v-b/refkv/blob/main/notes/mrc.md.\n"""\n'
        'REL = "../data/b.txt"\n'
    ),
    "data/b.txt": "b\n",
    "CHANGELOG.md": "notes/mrc.md\n",
    "docs-site/moved.json": '{"older/page": "notes/mrc#a", '
                            '"split/page": {"to": "notes/mrc", "else": "https://e.org/x", "anchors": {"a-1": "a1"}}, '
                            '"split2/page": {"to": "README", "else": "notes/mrc"}}\n',
    "data/a.bin": b"\0notes/mrc.md data/b.txt",  # a binary file
}
# a dated change note, a format's and a hub's: a record, whose prose names where things were that day
NOTES = (f"{paths.template('changes', 'mrc')}/2026-01-01-a.md", f"{paths.rel(paths.CHANGES)}/hub/2026-01-01-b.md")
NOTE = ("In `notes/mrc.md` and notes/<p>.md, data/b.txt ([m]({up}notes/mrc.md#a)), "
        "<https://github.com/d-v-b/refkv/blob/main/" "notes/mrc.md>.\n")
BEFORE |= {note: NOTE.format(up="../" * note.count("/")) for note in NOTES}



def rendered(path: str) -> bool:
    """Whether the made-up site renders `path`."""
    return not path.endswith("plan.md")


def git(root: Path, *args: str) -> None:
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", *args],
                   cwd=root, check=True, capture_output=True)


def repository(root: Path, files: dict[str, str | bytes]) -> None:
    git(root, "init", "-q")
    for name, data in files.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_bytes(data if isinstance(data, bytes) else data.encode("utf-8"))
    git(root, "add", ".")
    git(root, "commit", "-q", "-m", "before")


def test_relink(tmp_path: Path):
    repository(tmp_path, BEFORE)
    (tmp_path / "fmt" / "mrc").mkdir(parents=True)
    git(tmp_path, "mv", "notes/mrc.md", "fmt/mrc/spec.md")  # a file that moved
    git(tmp_path, "mv", "notes/plan.md", "fmt/mrc/plan.md")
    (tmp_path / "store").mkdir()
    git(tmp_path, "mv", "data", "store/data")  # a directory moved whole
    table = relink.placeholder_table({"spec": "notes/{p}.md", "same": "s/{p}"},
                                     {"spec": "fmt/{p}/spec.md", "same": "s/{p}"})
    changed, warnings = relink.relink(tmp_path, table, rendered)
    assert changed == [*sorted(["README.md", "fmt/mrc/spec.md", "notes/mrc-dataset.md", "tool.py", *NOTES]),
                       "docs-site/moved.json"]
    assert warnings == ["fmt/mrc/spec.md: nothing.md: names no file, from where the file was or is"]

    def read(name: str) -> str:
        return (tmp_path / name).read_text(encoding="utf-8")

    # a file that did not move: its links to what moved, its URLs of main, its paths written out (whole
    # paths alone), its placeholder forms, its code
    assert read("README.md") == (
        "# Top\n\n"
        '[m](fmt/mrc/spec.md#a) [d](notes/mrc-dataset.md) [dir](store/data/) [b](store/data/b.txt "title")\n'
        "See `fmt/mrc/spec.md`, notes/mrc-dataset.md, notes/mrc.md.orig, x/notes/mrc.md and fmt/mrc/spec.md.\n"
        "<https://github.com/d-v-b/refkv/blob/main/" "fmt/mrc/spec.md#a> "
        "https://github.com/d-v-b/refkv/tree/main/store/data/\n"
        "https://github.com/d-v-b/refkv/blob/v1/notes/mrc.md\n"
        "Each document: fmt/<p>/spec.md, and its data: store/data/<p>/.\n\n"
        "```text\nstore/data/b.txt\n```\n\n"
        "[ref]: fmt/mrc/spec.md#b\n"
    )
    assert read("notes/mrc-dataset.md") == "[m](../fmt/mrc/spec.md) [e](https://example.com/notes/mrc.md)\n"
    # a file that moved links from its new place, to itself too
    assert read("fmt/mrc/spec.md") == (
        "# MRC\n\n"
        "[d](../../notes/mrc-dataset.md#top) [r](../../README.md) [s](../../notes/sub/x.txt?raw=1#L2) [self](#a) "
        "[me](spec.md#a) [gone](nothing.md)\n\n## a\n"
    )
    assert read("tool.py") == (
        '"""Usage: python tool.py fmt/mrc/spec.md\n\n'
        'Reads store/data/b.txt and fmt/{p}/spec.md; see https://github.com/d-v-b/refkv/blob/main/fmt/mrc/spec.md.\n'
        '"""\nREL = "../data/b.txt"\n'
    )
    # a change note's links and URLs, but not its prose
    for note in NOTES:
        assert read(note) == ("In `notes/mrc.md` and notes/<p>.md, data/b.txt "
                              f"([m]({'../' * note.count('/')}fmt/mrc/spec.md#a)), "
                              "<https://github.com/d-v-b/refkv/blob/main/" "fmt/mrc/spec.md>.\n")
    # the changelog, and binary files, as they were
    assert read("CHANGELOG.md") == BEFORE["CHANGELOG.md"]
    assert (tmp_path / "store" / "data" / "a.bin").read_bytes() == BEFORE["data/a.bin"]
    # the moved document's old page redirects to its new one, as does a page that redirected to it (by its
    # `to`, where it names two pages); a document the site does not render has no page to redirect to
    assert json.loads(read("docs-site/moved.json")) == {"notes/mrc": "fmt/mrc/spec", "older/page": "fmt/mrc/spec#a",
                                                        "split/page": {"to": "fmt/mrc/spec", "else": "https://e.org/x",
                                                                       "anchors": {"a-1": "a1"}},
                                                        "split2/page": {"to": "README", "else": "fmt/mrc/spec"}}
    # a second run changes nothing
    snapshot = {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file() and ".git" not in p.parts}
    assert relink.relink(tmp_path, table, rendered) == ([], warnings)
    assert snapshot == {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file() and ".git" not in p.parts}


def test_moves_from():
    # a directory's files moved together, but git paired two identical ones crosswise
    renames = {"d/a/s": "e/b/s", "d/b/s": "e/a/s", "d/a/t": "e/a/t", "d/b/t": "e/b/t", "k/f.md": "m/g.md"}
    old = relink.with_parents([*renames, "k/h.md"])
    new = relink.with_parents([*renames.values(), "k/h.md"])
    moves = relink.moves_from(renames, old, new)
    assert moves.files == {"d/a/s": "e/a/s", "d/b/s": "e/b/s", "d/a/t": "e/a/t", "d/b/t": "e/b/t",
                           "k/f.md": "m/g.md"}
    assert moves.dirs == {"d": "e"}  # not d/a nor d/b (their votes split), nor k (still in use)
    assert moves.map("d/a/untracked") == "e/a/untracked"
    assert moves.map("k/h.md") is None


def test_placeholder_table():
    table = relink.placeholder_table({"corpus": "c/corpus_{m}.txt", "same": "s/{p}", "dir": "fx/{p}/"},
                                     {"corpus": "f/{p}/corpus.txt", "same": "s/{p}", "dir": "f/{p}/fixtures"})
    assert table["c/corpus_<m>.txt"] == "f/<p>/corpus.txt"
    assert table["c/corpus_<p>.txt"] == "f/<p>/corpus.txt"
    assert table["c/corpus_{m}.txt"] == "f/{p}/corpus.txt"
    assert table["c/corpus_<format>.txt"] == "f/<format>/corpus.txt"
    assert table["fx/<p>"] == "f/<p>/fixtures"
    assert not any(k.startswith("s/") for k in table)


def test_no_renames(tmp_path: Path):
    repository(tmp_path, {"a.md": "a\n"})
    with pytest.raises(relink.RelinkError, match="no renames in the index"):
        relink.relink(tmp_path, {}, rendered)


def test_unresolvable_rename_map():
    renames = relink.parse_renames("R100\0a/x\0b/x\0R100\0c/x\0b/x\0")
    with pytest.raises(relink.RelinkError, match="unresolvable rename map: several files move to b/x"):
        relink.moves_from(renames, relink.with_parents(["a/x", "c/x"]), relink.with_parents(["b/x"]))


@pytest.mark.parametrize("moves", [
    [("d/b", "d/c"), ("d/a", "d/b")],  # a chain of two moves
    [("d/c", "d/x"), ("d/b", "d/c"), ("d/a", "d/b")],  # of three
    [("d/a", "d/t"), ("d/b", "d/a"), ("d/t", "d/b")],  # a swap
])
def test_chained_rename_map(tmp_path: Path, moves: list[tuple[str, str]]):
    # d/b stays a path of the tree, so git pairs none of the chain's moves
    files = [there for i, (there, _) in enumerate(moves) if there not in {h for _, h in moves[:i]}]  # HEAD's
    head: dict[str, str | bytes] = {f: f"{f}\n" for f in files}
    repository(tmp_path, head | {"e/x": "x\n"})
    git(tmp_path, "mv", "e/x", "e/y")  # a move git does pair
    for there, here in moves:
        git(tmp_path, "mv", there, here)
    with pytest.raises(relink.RelinkError, match="both moves and is moved to"):
        relink.read_moves(tmp_path)


def test_moves_beside_an_empty_file(tmp_path: Path):
    # a moved empty file, and a file emptied whose text another took: no chain
    repository(tmp_path, {"a/py.typed": "", "pkg/__init__.py": "x = 1\n", "d/x.md": "x\n"})
    (tmp_path / "pkg" / "core.py").write_text("x = 1\n", encoding="utf-8")
    (tmp_path / "pkg" / "__init__.py").write_text("", encoding="utf-8")
    git(tmp_path, "add", "pkg")
    (tmp_path / "b").mkdir()
    git(tmp_path, "mv", "a/py.typed", "b/py.typed")
    git(tmp_path, "mv", "d/x.md", "d/y.md")
    assert relink.read_moves(tmp_path).files == {"a/py.typed": "b/py.typed", "d/x.md": "d/y.md"}


def test_unreadable_rename_map():
    with pytest.raises(relink.RelinkError, match="unreadable rename map"):
        relink.parse_renames("R100\0a\0")


def test_old_templates_not_json():
    with pytest.raises(relink.RelinkError, match="not JSON"):
        relink.read_templates("{")


def test_old_templates_not_templates():
    with pytest.raises(relink.RelinkError, match="not an object of kind to template"):
        relink.read_templates('{"templates": {"spec": 1}}')


def test_old_templates_unknown_placeholder():
    with pytest.raises(relink.RelinkError, match="other than"):
        relink.read_templates('{"spec": "x/{q}.md"}')


def test_redirect_to_a_page_that_leaves_the_site():
    moves = relink.Moves({"notes/x.md": "fmt/x/plan.md"}, {}, frozenset({"notes/x.md"}), frozenset({"fmt/x/plan.md"}))
    with pytest.raises(relink.RelinkError, match=r"older/page redirects to notes/x, which moves to fmt/x/plan\.md"):
        relink.add_redirects('{"older/page": "notes/x#a"}', moves, rendered)


def test_site_pages():
    pages = relink.site_pages()  # docs-site/conf.py's own patterns
    assert pages("README.md")
    assert pages(paths.template("spec", "x"))
    assert not pages(paths.template("fixtures", "x") + "/README.md")
    assert not pages(f"{paths.rel(paths.DOCS_SITE)}/_build/x.md")


@pytest.mark.parametrize("text", ["[]", '{"a": 1}', '{"a": {"to": "b"}}', '{"a": {"to": "b", "else": "c", "x": "d"}}',
                                  '{"a": {"to": "b", "else": "c", "anchors": 1}}',
                                  '{"a": {"to": "b", "else": "c", "anchors": {"d": 1}}}'])
def test_redirects_not_an_object(text: str):
    moves = relink.Moves({}, {}, frozenset(), frozenset())
    with pytest.raises(relink.RelinkError, match="not an object of old docname to new"):
        relink.add_redirects(text, moves, rendered)


def test_main_bad_placeholder(capsys: pytest.CaptureFixture[str]):
    assert relink.main(["relink.py", "--old-templates", "-", "--placeholder", "x"], lambda: "{}") == 2
    assert "not OLD=NEW" in capsys.readouterr().err
