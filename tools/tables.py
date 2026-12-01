"""The documents' tables of facts that have a machine-readable source, written from that source.

    uv run python tools/tables.py          # write every generated table (`just profiles` runs it)
    uv run python tools/tables.py check    # fail on a table that is not its source's (`just sections`)

A document marks such a table by a pair of marker comments, and the table is committed, so that
the document reads whole on GitHub too:

    <!-- generated:<block> -->
    | ... the table ... |
    <!-- /generated -->

Unlike the cross-format blocks (`<!-- profiles:<block> -->`, tools/blocks.py), which the site
renders at build time from every format's files, a generated table is one document's own text,
and so is normative where its document is: tools/changelog.py reads it as the document's text, so
that a change of its source that changes the table is recorded as a change of the document.

The blocks, and the documents that must mark each (`REQUIRED`):

- `cmo-type`, in each format's document (formats/<p>/spec.md), its section 1: the table of the
  type `ConventionMetadata`, its convention's metadata object at each version, from the profile
  registry (formats/<p>/profile.json), as tools/profiles.py's `cmo` writes the CMO;
- `codecs`, in spec/stored-array.md §3.2
  <https://github.com/d-v-b/refkv/blob/main/spec/stored-array.md#32-the-list>: the list of the
  IR's codecs, from the Rust core's `array::CODECS` (rust/refkv-core/src/array.rs), which names
  each codec, its parameters and
  the Arrow type of each parameter a unit may give as a column. Those cells are written from it,
  a row for each codec in its order; the other cells (what the codec takes, the parameters'
  values and what its decoding makes) are prose, kept from the table as it is, and must be
  written for a codec the source adds.
"""

from __future__ import annotations

import re
import sys
from collections.abc import Callable

import paths
import profiles

ROOT = paths.ROOT
# a pair of markers and the table between them, which holds no marker and may be none (a new
# document's empty pair): so that a pair never reaches past its own close marker, nor an unclosed
# one into the next block
BLOCK = re.compile(r"(<!-- generated:([\w-]+) -->\n)(?:((?:(?!<!-- /?generated).)*?)\n)?(<!-- /generated -->)",
                   re.DOTALL)
# a line that is, or looks meant to be, a marker, of a pair or not
MARKER = re.compile(r"^[ \t]*<!--[ \t]*(?:generated:|/generated\b)[^\n]*-->[ \t\r]*$", re.MULTILINE)
STORED_ARRAY = paths.rel(paths.SPEC / "stored-array.md")
ARRAY_RS = paths.rel(paths.CORE / "src" / "array.rs")


class TableError(ValueError):
    """A generated table that cannot be written: a block no renderer has, or a source or table
    that does not parse."""


# --- the CMO's type, from the registry -------------------------------------------------------


def cmo_type(e: dict) -> str:
    """The table of a format's `ConventionMetadata`: its CMO at version 0 and at a version N from
    1 (`profiles.cmo`, the URLs of each)."""
    zero, tagged = profiles.cmo(e | {"version": 0}), profiles.cmo(e | {"version": 1})
    tag = f"zarrify-{e['name']}-v"
    at_n = {k: v.replace(f"{tag}1/", f"{tag}<N>/") for k, v in tagged.items()}

    def versions(key: str) -> str:
        return f'at version 0, `"{zero[key]}"`; at version `N` ≥ 1, `"{at_n[key]}"`'

    rows = [
        "| member | type | presence | value |",
        "|---|---|---|---|",
        f'| `uuid` | string | required | `"{zero["uuid"]}"`, the same for every version |',
        f"| `schema_url` | string | required | {versions('schema_url')} |",
        f"| `spec_url` | string | required | {versions('spec_url')} |",
        f'| `name` | string | required | `"{zero["name"]}"` |',
        f'| `description` | string | required | `"{zero["description"]}"` |',
    ]
    return "\n".join(rows)


def render_cmo_type(path: str, _old: str) -> str:
    by_doc = {paths.template("spec", e["name"]): e for e in profiles.load()}
    if path not in by_doc:
        raise TableError(f"{path}: the block cmo-type is only a format's document's")
    return cmo_type(by_doc[path])


# --- the IR's codecs, from array::CODECS -----------------------------------------------------

# an entry of CODECS: its name, and its parameters, a slice literal or the name of a constant
CODEC_ENTRY = re.compile(r'CodecEntry\s*\{\s*name:\s*"([^"]+)",\s*parameters:\s*(&\[.*?\]|[A-Z_]+),?\s*\}', re.DOTALL)
# a parameter of an entry: fixed("x"), or ParamEntry { name: "x", column: Some(ColumnType::T) | None }
PARAM = re.compile(r'fixed\("([^"]+)"\)'
                   r'|ParamEntry\s*\{\s*name:\s*"([^"]+)",\s*column:\s*(?:Some\(ColumnType::(\w+)\)|None),?\s*\}')


def parameters(literal: str) -> list[tuple[str, str | None]]:
    """The parameters a slice literal of ParamEntry lists: each one's name, and its column's
    Arrow type or None, in order."""
    body = literal.strip().removeprefix("&[").removesuffix("]")
    found = [(m.group(1) or m.group(2), m.group(3)) for m in PARAM.finditer(body)]
    if PARAM.sub("", body).strip(" \n,") != "":
        raise TableError(f"{ARRAY_RS}: a parameter list this does not read: {literal!r}")
    return found


def codecs(source: str) -> list[tuple[str, list[tuple[str, str | None]]]]:
    """array.rs's `CODECS`: each codec's name and its parameters, in order."""
    m = re.search(r"pub const CODECS: &\[CodecEntry\] = &\[(.*?)\n\];", source, re.DOTALL)
    if m is None:
        raise TableError(f"{ARRAY_RS}: no `pub const CODECS: &[CodecEntry] = &[ ... ];`")
    body = re.sub(r"//[^\n]*", "", m.group(1))  # a commented-out entry is none
    if CODEC_ENTRY.sub("", body).strip(" \n,") != "":
        raise TableError(f"{ARRAY_RS}: an entry of CODECS this does not read")
    out = []
    for name, given in CODEC_ENTRY.findall(body):
        literal = given
        if not given.startswith("&["):
            const = re.search(rf"const {given}: &\[ParamEntry\] = (&\[.*?\]);", source, re.DOTALL)
            if const is None:
                raise TableError(f"{ARRAY_RS}: no constant {given}, the parameters of {name}")
            literal = const.group(1)
        out.append((name, parameters(literal)))
    if not out:
        raise TableError(f"{ARRAY_RS}: CODECS has no entry")
    return out


CODEC_COLUMNS = ["Codec", "Takes", "Parameters", "Columns", "The parameters' values", "Decoding makes"]
# the cells of a row that are prose, by column, and kept from the table
PROSE = (1, 4, 5)


def cells(row: str) -> list[str]:
    """A table row's cells, `\\|` kept inside its cell."""
    inner = row.strip()
    if not (inner.startswith("|") and inner.endswith("|")):
        raise TableError(f"{STORED_ARRAY}: not a table row: {row!r}")
    return [c.strip() for c in re.split(r"(?<!\\)\|", inner[1:-1])]


def render_codecs(path: str, old: str) -> str:
    if path != STORED_ARRAY:
        raise TableError(f"{path}: the block codecs is only {STORED_ARRAY}'s")
    lines = old.split("\n") if old else []
    if len(lines) < 2 or cells(lines[0]) != CODEC_COLUMNS:
        raise TableError(f"{path}: the codecs table's header is not | {' | '.join(CODEC_COLUMNS)} |")
    if not all(re.fullmatch(r":?-+:?", c) for c in cells(lines[1])) or len(cells(lines[1])) != len(CODEC_COLUMNS):
        raise TableError(f"{path}: the codecs table's second line is not its header's separator")
    prose: dict[str, list[str]] = {}
    for line in lines[2:]:
        row = cells(line)
        if len(row) != len(CODEC_COLUMNS) or not re.fullmatch(r"`[^`]+`", row[0]):
            raise TableError(f"{path}: a row of the codecs table is not a codec's six cells: {line!r}")
        prose[row[0].strip("`")] = row
    out = ["| " + " | ".join(CODEC_COLUMNS) + " |", "| " + " | ".join("---" for _ in CODEC_COLUMNS) + " |"]
    for name, params in codecs((ROOT / ARRAY_RS).read_text(encoding="utf-8")):
        kept = prose.get(name, [""] * len(CODEC_COLUMNS))
        row = [""] * len(CODEC_COLUMNS)
        row[0] = f"`{name}`"
        row[2] = ", ".join(f"`{p}`" for p, _ in params) or "none"
        row[3] = ", ".join(f"`{p}`: `{t}`" for p, t in params if t is not None) or "none"
        for i in PROSE:
            row[i] = kept[i]
        if not params:
            row[4] = "none"
        out.append("| " + " | ".join(row) + " |")
    return "\n".join(out)


def unwritten(path: str, text: str) -> list[str]:
    """The codecs of the codecs table of `text` with a prose cell left empty."""
    out = []
    for m in BLOCK.finditer(text):
        if m.group(2) == "codecs":
            for line in (m.group(3) or "").split("\n")[2:]:
                row = cells(line)
                empty = [CODEC_COLUMNS[i] for i in PROSE if not row[i]]
                if row[2] != "none" and row[4] == "none":  # a codec that gained parameters
                    empty.append(CODEC_COLUMNS[4])
                if empty:
                    out.append(f"{path}: the codec {row[0]} has no {', '.join(empty)}: write them in its row")
    return out


# --- the blocks ------------------------------------------------------------------------------

RENDERERS: dict[str, Callable[[str, str], str]] = {"cmo-type": render_cmo_type, "codecs": render_codecs}


def required() -> dict[str, list[str]]:
    """Each block, and the documents that must mark it once."""
    return {"cmo-type": [paths.template("spec", n) for n in paths.names()], "codecs": [STORED_ARRAY]}


def documents() -> dict[str, str]:
    """The documents that may mark a block: those the checks of the documents read
    (`profiles.documents`)."""
    return profiles.documents()


def render(path: str, text: str) -> str:
    """`text`, the document at `path`, with each block's table written from its source."""

    def one(m: re.Match[str]) -> str:
        make = RENDERERS.get(m.group(2))
        if make is None:
            raise TableError(f"{path}: no renderer of the block {m.group(2)!r} (tools/tables.py)")
        return m.group(1) + make(path, m.group(3) or "") + "\n" + m.group(4)

    return BLOCK.sub(one, text)


def derived(texts: dict[str, str] | None = None) -> tuple[dict[str, str], list[str]]:
    """Each document of `texts` (by default, `documents()`) that marks a block, with its tables
    written; and the problems: a marker line that is not one of a pair (its document is then not
    written), a block no renderer has, a table that does not parse, a document `required` names
    that does not mark its block once, and a prose cell left empty."""
    out, problems, prose = _derived(texts)
    return out, problems + prose


def _derived(texts: dict[str, str] | None) -> tuple[dict[str, str], list[str], list[str]]:
    """`derived`'s documents, its problems of the documents' form, and its prose cells left empty."""
    texts = documents() if texts is None else texts
    out, problems, prose = {}, [], []
    for block, docs in required().items():
        for doc in docs:
            n = sum(1 for m in BLOCK.finditer(texts.get(doc, "")) if m.group(2) == block)
            if n != 1:
                problems.append(f"{doc}: marks the block {block!r} {n} times, not once")
    for doc in required().get("cmo-type", []):
        found = [m for m in BLOCK.finditer(texts.get(doc, "")) if m.group(2) == "cmo-type"]
        if len(found) == 1 and found[0].group(0) not in profiles.declaration(texts[doc]):
            problems.append(f"{doc}: its block 'cmo-type' is not in its declaration, its section 1")
    for path, text in texts.items():
        paired = {i for m in BLOCK.finditer(text) for i in (m.start(1), m.start(4))}
        stray = [m.start() for m in MARKER.finditer(text) if m.start() not in paired]
        if stray:
            problems.append(f"{path}:{text.count(chr(10), 0, stray[0]) + 1}: a marker of a generated table "
                            "that is not one of a pair around a table")
            continue
        if BLOCK.search(text) is None:
            continue
        try:
            out[path] = render(path, text)
        except TableError as e:
            problems.append(str(e))
            continue
        prose += unwritten(path, out[path])
    return out, problems, prose


def stale(texts: dict[str, str] | None = None) -> list[str]:
    """The documents whose generated tables are not their sources', and the problems of
    `derived`."""
    texts = documents() if texts is None else texts
    out, problems = derived(texts)
    return [f"{p}: a generated table is stale (run `uv run python tools/tables.py`)"
            for p, text in out.items() if texts[p] != text] + problems


def main(argv: list[str]) -> int:
    if argv[:1] == ["check"]:
        problems = stale()
        for p in problems:
            print(p, file=sys.stderr)
        return 1 if problems else 0
    if argv:
        print(__doc__, file=sys.stderr)
        return 2
    out, problems, prose = _derived(None)
    for p in problems + prose:
        print(p, file=sys.stderr)
    if problems:  # a document whose blocks are not in their form is not written at all
        print("wrote nothing: fix the documents' blocks first", file=sys.stderr)
        return 1
    for path, text in out.items():
        if (ROOT / path).read_text(encoding="utf-8") != text:
            (ROOT / path).write_text(text, encoding="utf-8")
    print(f"wrote the generated tables of {len(out)} documents")
    return 1 if prose else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
