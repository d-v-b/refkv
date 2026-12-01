"""The documents' generated tables (tables.py): one test of what it writes, one per problem it reports."""

import paths
import profiles
import pytest
import tables

ARRAY_RS = """
pub const CODECS: &[CodecEntry] = &[
    CodecEntry { name: "zlib", parameters: &[] },
    // a comment between entries, and an entry commented out
    // CodecEntry { name: "lzf", parameters: &[] },
    CodecEntry { name: "skip", parameters: &[fixed("length")] },
    CodecEntry {
        name: "h264",
        parameters: PICTURE,
    },
];

const PICTURE: &[ParamEntry] = &[fixed("setup"), ParamEntry { name: "sync", column: Some(ColumnType::UInt64) }];
"""
HEADER = "| " + " | ".join(tables.CODEC_COLUMNS) + " |\n| --- | --- | --- | --- | --- | --- |\n"


def block(name: str, table: str) -> str:
    return f"Before.\n\n<!-- generated:{name} -->\n{table}\n<!-- /generated -->\n\nAfter.\n"


@pytest.fixture
def array_rs(tmp_path, monkeypatch):
    """A root whose array.rs is ARRAY_RS."""
    (tmp_path / tables.ARRAY_RS).parent.mkdir(parents=True)
    (tmp_path / tables.ARRAY_RS).write_text(ARRAY_RS, encoding="utf-8")
    monkeypatch.setattr(tables, "ROOT", tmp_path)
    monkeypatch.setattr(tables, "required", dict)
    return tmp_path


def test_the_generated_tables_are_current():
    assert tables.stale() == []


@pytest.mark.usefixtures("array_rs")
def test_what_is_written():
    """A codecs table, written from CODECS (as rustfmt lays an entry out, too): a row per codec in its
    order, its names, parameters and columns written and its prose kept, a codec it no longer has
    (commented out) dropped, and a codec without parameters given none; the CMO's type of an entry,
    from the registry, into an empty pair of markers too, and of a name that ends as a tag does."""
    assert tables.codecs(ARRAY_RS) == [("zlib", []), ("skip", [("length", None)]),
                                       ("h264", [("setup", None), ("sync", "UInt64")])]
    old = HEADER + (
        "| `h264` | a unit | x | x | `setup`: a place; `sync`: 1 at a sync point | a picture |\n"
        "| `lzf` | g | none | none | none | g |\n"
        "| `skip` | bytes | stale | stale | `length`: a count | the rest |\n"
        "| `zlib` | a stream | none | none | x | its bytes |"
    )
    want = HEADER + (
        "| `zlib` | a stream | none | none | none | its bytes |\n"
        "| `skip` | bytes | `length` | none | `length`: a count | the rest |\n"
        "| `h264` | a unit | `setup`, `sync` | `sync`: `UInt64` | `setup`: a place; `sync`: 1 at a sync point "
        "| a picture |"
    )
    texts = {tables.STORED_ARRAY: block("codecs", old)}
    assert tables.derived(texts) == ({tables.STORED_ARRAY: block("codecs", want)}, [])
    tiff = next(e for e in profiles.load() if e["name"] == "tiff")
    doc = paths.template("spec", "tiff")
    empty = "## 1. Declaration\n\n<!-- generated:cmo-type -->\n<!-- /generated -->\n\n## 2. Next\n"
    assert tables.derived({doc: empty}) == ({doc: empty.replace("-->\n<", f"-->\n{tables.cmo_type(tiff)}\n<")}, [])
    named_v1 = tables.cmo_type(tiff | {"name": "x-v1"}).split("\n")[3]
    assert "/formats/x-v1/schema.json" in named_v1
    assert "zarrify-x-v1-v<N>/" in named_v1
    rows = tables.cmo_type(tiff).split("\n")
    assert rows[2] == f'| `uuid` | string | required | `"{tiff["uuid"]}"`, the same for every version |'
    assert rows[4] == ('| `spec_url` | string | required | at version 0, '
                       '`"https://d-v-b.github.io/refkv/conventions/tiff/"`; at version `N` ≥ 1, '
                       '`"https://github.com/d-v-b/refkv/blob/zarrify-tiff-v<N>/formats/tiff/spec.md"` |')


def test_an_empty_pair_before_a_block(monkeypatch):
    """An empty pair of markers, then other text and another block: each pair is its own block,
    and neither reaches into the other."""
    doc = paths.template("spec", "tiff")
    monkeypatch.setattr(tables, "required", lambda: {"cmo-type": [doc]})
    text = ("## 1. Declaration\n\n<!-- generated:cmo-type -->\n<!-- /generated -->\n\n## 2. Next\n\n"
            "Prose.\n\n" + block("nothing", "| a |"))
    assert [m.group(2) for m in tables.BLOCK.finditer(text)] == ["cmo-type", "nothing"]
    _, problems = tables.derived({doc: text})
    assert problems == [f"{doc}: no renderer of the block 'nothing' (tools/tables.py)"]


@pytest.mark.usefixtures("array_rs")
def test_a_stray_marker():
    """An open marker left without its close, before a block."""
    old = HEADER + "| `zlib` | a stream | none | none | none | its bytes |"
    text = "<!-- generated:codecs -->\nstray\n\n" + block("codecs", old)
    _, problems = tables.derived({tables.STORED_ARRAY: text})
    stray = "a marker of a generated table that is not one of a pair around a table"
    assert problems == [f"{tables.STORED_ARRAY}:1: {stray}"]
    _, problems = tables.derived({tables.STORED_ARRAY: "Text.\n<!-- /generated --> \n"})
    assert problems == [f"{tables.STORED_ARRAY}:2: {stray}"]


def test_writing_with_a_problem_of_form(array_rs, monkeypatch):
    """`tables.py` (write mode) writes nothing while a document's blocks are not in their form, and
    writes the tables, though it fails, when only a prose cell is left empty."""
    good = paths.template("spec", "tiff")
    stale = block("codecs", HEADER + "| `zlib` | a stream | none | none | none | its bytes |")
    files = {tables.STORED_ARRAY: stale, good: "No block.\n", "spec/bad.md": block("nothing", "| a |")}
    for name, text in files.items():
        (array_rs / name).parent.mkdir(parents=True, exist_ok=True)
        (array_rs / name).write_text(text, encoding="utf-8")
    read = lambda: {n: (array_rs / n).read_text(encoding="utf-8") for n in files}  # noqa: E731
    monkeypatch.setattr(tables, "documents", read)
    assert tables.main([]) == 1
    assert read() == files
    (array_rs / "spec/bad.md").write_text("No block.\n", encoding="utf-8")
    assert tables.main([]) == 1  # skip and h264 have no prose yet
    assert "| `skip` | " in read()[tables.STORED_ARRAY]


@pytest.mark.usefixtures("array_rs")
def test_a_block_with_no_renderer():
    _, problems = tables.derived({"spec/x.md": block("nothing", "| a |")})
    assert problems == ["spec/x.md: no renderer of the block 'nothing' (tools/tables.py)"]


@pytest.mark.usefixtures("array_rs")
def test_a_block_in_another_document():
    _, problems = tables.derived({"spec/x.md": block("codecs", HEADER.strip())})
    assert problems == [f"spec/x.md: the block codecs is only {tables.STORED_ARRAY}'s"]


def test_a_required_block_missing(monkeypatch):
    monkeypatch.setattr(tables, "required", lambda: {"cmo-type": [paths.template("spec", "tiff")]})
    _, problems = tables.derived({paths.template("spec", "tiff"): "No table.\n"})
    assert problems == [f"{paths.template('spec', 'tiff')}: marks the block 'cmo-type' 0 times, not once"]


@pytest.mark.usefixtures("array_rs")
def test_a_codec_without_its_prose():
    """A codec CODECS adds: its row is written, and its prose must be."""
    old = HEADER + "| `zlib` | a stream | none | none | none | its bytes |"
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", old)})
    missing = "has no Takes, The parameters' values, Decoding makes: write them in its row"
    assert problems == [f"{tables.STORED_ARRAY}: the codec `skip` {missing}",
                        f"{tables.STORED_ARRAY}: the codec `h264` {missing}"]


@pytest.mark.usefixtures("array_rs")
def test_a_codec_that_gained_parameters():
    """A codec whose row says its parameters' values are none, which CODECS now gives some."""
    old = HEADER + (
        "| `zlib` | a stream | none | none | none | its bytes |\n"
        "| `skip` | bytes | none | none | none | the rest |\n"
        "| `h264` | a unit | x | x | `setup`: a place; `sync`: 1 at a sync point | a picture |"
    )
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", old)})
    assert problems == [f"{tables.STORED_ARRAY}: the codec `skip` has no The parameters' values: write them in its row"]


@pytest.mark.usefixtures("array_rs")
def test_a_codecs_table_with_another_header():
    old = "| Codec | Takes |\n| --- | --- |"
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", old)})
    header = " | ".join(tables.CODEC_COLUMNS)
    assert problems == [f"{tables.STORED_ARRAY}: the codecs table's header is not | {header} |"]


@pytest.mark.usefixtures("array_rs")
def test_a_codecs_table_without_its_separator():
    old = HEADER.split("\n")[0] + "\n| `zlib` | a stream | none | none | none | its bytes |"
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", old)})
    assert problems == [f"{tables.STORED_ARRAY}: the codecs table's second line is not its header's separator"]


def test_a_cmo_type_outside_the_declaration(monkeypatch):
    tiff = paths.template("spec", "tiff")
    monkeypatch.setattr(tables, "required", lambda: {"cmo-type": [tiff]})
    entry = next(e for e in profiles.load() if e["name"] == "tiff")
    text = "## 1. Declaration\n\nText.\n\n## 2. Next\n\n" + block("cmo-type", tables.cmo_type(entry))
    _, problems = tables.derived({tiff: text})
    assert problems == [f"{tiff}: its block 'cmo-type' is not in its declaration, its section 1"]


@pytest.mark.usefixtures("array_rs")
def test_a_codecs_row_that_is_not_a_codecs():
    old = HEADER + "| zlib | a stream | none | none | none | its bytes |"
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", old)})
    assert problems == [(f"{tables.STORED_ARRAY}: a row of the codecs table is not a codec's six cells: "
                         "'| zlib | a stream | none | none | none | its bytes |'")]


def test_an_entry_of_codecs_it_does_not_read(array_rs):
    source = ARRAY_RS.replace("&[] },", "&[] }, codec!(lzf),", 1)
    (array_rs / tables.ARRAY_RS).write_text(source, encoding="utf-8")
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", HEADER.strip())})
    assert problems == [f"{tables.ARRAY_RS}: an entry of CODECS this does not read"]


def test_a_parameter_it_does_not_read(array_rs):
    source = ARRAY_RS.replace('fixed("length")', 'param("length")')
    (array_rs / tables.ARRAY_RS).write_text(source, encoding="utf-8")
    _, problems = tables.derived({tables.STORED_ARRAY: block("codecs", HEADER.strip())})
    assert problems == [f"{tables.ARRAY_RS}: a parameter list this does not read: '&[param(\"length\")]'"]
