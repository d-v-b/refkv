"""The tables of codec names in the format documents (each one's section **Arrays**, spec/zarrify/<p>.md):
together they name every codec the Rust core writes, each with one Python package wherever it is
named, and refkv's `zarr.codecs` entry points are their codecs of the package refkv."""

import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HEADER = "| codec | whose name | its Python package |"  # and, in most documents, `specified in |`
# the core's strings of a codec name's form that name no codec: the chunk map's schema metadata key
# (spec/stored-array.md §4.1 <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#41-the-arrow-schema>)
NOT_CODECS = {"refkv.chunk_map"}


def tables() -> dict[str, dict[str, str]]:
    """Each format document's table of codec names, by document: each codec and its Python package."""
    out = {}
    for path in sorted((ROOT / "spec" / "zarrify").glob("*.md")):
        text = path.read_text(encoding="utf-8")
        if HEADER in text:
            table = text[text.index(HEADER):].split("\n\n")[0]
            out[path.stem] = dict(re.findall(r"^\| `([^`]+)` \| [^|]+ \| ([^|]+?) \|", table, re.MULTILINE))
    return out


def test_the_tables_name_every_codec_refkv_writes_and_provides():
    found = tables()
    assert found, "no format document has a table of codec names"
    names: dict[str, str] = {}
    for doc, table in found.items():
        assert list(table) == sorted(table), doc
        for codec, package in table.items():
            assert names.setdefault(codec, package) == package, f"{doc}: {codec} is of {package}, elsewhere {names[codec]}"
    core = set()
    for path in (ROOT / "rust" / "refkv-ir" / "src").rglob("*.rs"):
        core |= set(re.findall(r'"(imagecodecs_\w+|numcodecs\.\w+|refkv\.\w+)"', path.read_text(encoding="utf-8")))
    core -= NOT_CODECS
    assert core <= set(names), core - set(names)
    pyproject = tomllib.loads((ROOT / "python" / "pyproject.toml").read_text(encoding="utf-8"))
    assert set(pyproject["project"]["entry-points"]["zarr.codecs"]) == {n for n, p in names.items() if p == "refkv"}
