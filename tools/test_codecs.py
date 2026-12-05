"""The tables of codec names in the format documents (each one's section **Arrays**, formats/<p>/spec.md):
together they name every codec the Rust core writes, each with one Python package wherever it is
named, and refkv's `zarr.codecs` entry points are their codecs of the package refkv; and each
document's table names every codec the document names, so that it reads alone."""

import re
import tomllib

import paths

HEADER = "| codec | whose name | its Python package |"  # and, in most documents, `specified in |`
# the core's strings of a codec name's form that name no codec: the chunk map's, the manifest's and the arrays table's
# schema metadata keys (spec/stored-array.md §4.1
# <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#41-the-arrow-schema>, §4.3
# <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#43-the-manifest> and §4.4
# <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#44-the-arrays-table>)
NOT_CODECS = {"refkv.chunk_map", "refkv.manifest", "refkv.arrays"}


def documents() -> dict[str, str]:
    return {name: p.read_text(encoding="utf-8") for name, p in paths.each("spec").items()}


def tables() -> dict[str, dict[str, str]]:
    """Each format document's table of codec names, by document: each codec and its Python package."""
    out = {}
    for stem, text in documents().items():
        if HEADER in text:
            table = text[text.index(HEADER):].split("\n\n")[0]
            out[stem] = dict(re.findall(r"^\| `([^`]+)` \| [^|]+ \| ([^|]+?) \|", table, re.MULTILINE))
    return out


def test_the_tables_name_every_codec_refkv_writes_and_provides():
    found = tables()
    assert found, "no format document has a table of codec names"
    names: dict[str, str] = {}
    for doc, table in found.items():
        assert list(table) == sorted(table), doc
        for codec, package in table.items():
            known = names.setdefault(codec, package)
            assert known == package, f"{doc}: {codec} is of {package}, elsewhere {known}"
    core = set()
    for path in (paths.CORE / "src").rglob("*.rs"):
        core |= set(re.findall(r'"(imagecodecs_\w+|numcodecs\.\w+|refkv\.\w+)"', path.read_text(encoding="utf-8")))
    core -= NOT_CODECS
    assert core <= set(names), core - set(names)
    pyproject = tomllib.loads(paths.PYPROJECT.read_text(encoding="utf-8"))
    assert set(pyproject["project"]["entry-points"]["zarr.codecs"]) == {n for n, p in names.items() if p == "refkv"}


def test_each_table_names_the_codecs_its_document_names():
    """A document's table names every codec the document names (`"name": "<codec>"`) that some table lists.
    A document without a table (its arrays pass the source's codecs through) may name only
    zarr-python's. Not caught: a codec no table lists (the other test catches it when the Rust core
    writes it under an `imagecodecs_`, `numcodecs.` or `refkv.` name), a row missing for a codec the
    document never names in that form, and a mistyped header in a document none of whose named
    codecs another table lists with a package other than zarr-python."""
    found = tables()
    packages = {c: p for table in found.values() for c, p in table.items()}
    for doc, text in documents().items():
        named = set(re.findall(r'"name":\s*"([^"]+)"', text)) & set(packages)
        listed = set(found.get(doc, {}))
        if doc not in found:
            listed = {c for c in named if packages[c] == "zarr-python"}
        assert named <= listed, f"{doc}: {sorted(named - listed)}"
