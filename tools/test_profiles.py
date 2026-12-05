"""The profile registry (formats/<name>/profile.json) and what derives from it (profiles.py)."""

import json
import re
import tomllib
from pathlib import Path

import paths
import profiles
import pytest

ROOT = paths.ROOT
TIFF = paths.template("spec", "tiff")


def test_the_derived_files_are_current():
    assert profiles.stale() == []


def test_every_profile_has_its_documents():
    """Each entry has its convention document, whose header states the registry's version and
    UUID, with its schema and (a profile's) its Part 2, the profile, whose heading is numbered after
    Part 1; a profile has its rules schema and fixtures."""
    for e in profiles.load():
        files = paths.of(e["name"])
        doc = files.spec
        text = doc.read_text(encoding="utf-8")
        assert re.search(rf"^Convention version: {e['version']} .*UUID: `{e['uuid']}`", text, re.MULTILINE), doc
        assert files.schema.is_file(), doc
        if e["kind"] == "layout":
            assert "# Part 2. The profile" not in text, doc
            continue
        part1 = text[: text.index("\n# Part 2. The profile")]
        last = max(int(n) for n in re.findall(r"^## (\d+)\. ", part1, re.MULTILINE))
        assert profiles.profile_heading(e)[0] == str(last + 1), doc
        assert files.source_model.is_file(), doc
        assert files.source_model_doc.is_file(), doc
        assert files.fixtures.is_dir(), doc


def test_the_registry_is_validated():
    for bad, message in (({"kind": "image"}, "is not one of"), ({"sniff": "10"}, "signature"),
                         ({"kind": "store", "suffixes": []}, "signature"), ({"suffixes": []}, "suffixes"),
                         ({"uuid": "x"}, "not a UUID"), ({"name": "Tiff"}, "not a profile name"),
                         ({"name": "zarr-2"}, "join to one class name"),
                         ({"name": "tiff", "chosen_by": "tiff"}, "no profile names itself"),
                         ({"sniff": None}, "names the profile that chooses it"),
                         ({"sniff": None, "chosen_by": "ndpi"}, "not a profile with a signature"),
                         ({"sniff": None, "chosen_by": "zarr2"}, "not a profile with a signature"),
                         ({"media": "image"}, "media"),
                         ({"kind": "layout", "suffixes": [], "sniff": None, "store_run": None, "media": "audio"},
                          "a layout's"),
                         ({"kind": "store", "suffixes": [], "sniff": None, "store_run": {"form": "listed"}},
                          "a listed store run"),
                         ({"kind": "store", "suffixes": [], "sniff": None,
                           "store_run": {"form": "listed", "root_keys": {"precedence": 1, "names": ["a", "a"]}}},
                          "no key twice"),
                         ({"store_run": {"form": "sometimes"}}, "must be null"),
                         ({"store_run": {"form": "listed"}}, "a listed store run"),
                         ({"kind": "store", "suffixes": [], "sniff": None,
                           "store_run": {"form": "listed", "root_keys": {"precedence": 1}}}, "`names` or `suffix`"),
                         ({"kind": "store", "suffixes": [], "sniff": None,
                           "store_run": {"form": "listed", "root_keys": {"precedence": 1, "names": ["a/b"]}}},
                          "keys at the root"),
                         ({"store_run": {"form": "always"}}, "has `named` and `section`"),
                         ({"store_run": {"form": "always", "named": "x", "section": "y", "case": False}},
                          "`case` is only ever true")):
        entries = profiles.load()
        entries[0].update(bad)
        with pytest.raises(ValueError, match=message):
            profiles.validate(entries)


def test_a_store_profile_is_chosen_by_one_with_root_keys():
    entries = profiles.load()
    ome = next(e for e in entries if e["name"] == "ome-zarr")
    ome["chosen_by"] = None
    with pytest.raises(ValueError, match="names the profile that chooses it"):
        profiles.validate(entries)
    ome["chosen_by"] = "tiff"
    with pytest.raises(ValueError, match="with root keys"):
        profiles.validate(entries)


def test_a_profile_of_both_kinds_is_chosen_by_a_file_or_a_store_profile():
    entries = profiles.load()
    zarr3 = next(e for e in entries if e["name"] == "zarr3")
    zarr3["sniff"], zarr3["store_run"] = None, None
    for chooser in ("tiff", "zarr2"):
        zarr3["chosen_by"] = chooser
        profiles.validate(entries)
    zarr3["chosen_by"] = "ndpi"
    with pytest.raises(ValueError, match="with root keys"):
        profiles.validate(entries)


def test_two_store_profiles_never_name_one_root_key():
    entries = profiles.load()
    n5 = next(e for e in entries if e["name"] == "n5")
    n5["store_run"]["root_keys"]["names"] = [".zgroup"]
    with pytest.raises(ValueError, match="name one key"):
        profiles.validate(entries)


def test_a_suffix_never_hides_a_later_profiles_keys():
    entries = profiles.load()
    n5 = next(e for e in entries if e["name"] == "n5")
    for suffix in (".json", ".safetensors"):
        n5["store_run"]["root_keys"] = {"precedence": 20, "suffix": suffix}
        with pytest.raises(ValueError, match="later store profile's key"):
            profiles.validate(entries)
    # after the keys it would take, it takes none
    n5["store_run"]["root_keys"] = {"precedence": 70, "suffix": ".json"}
    profiles.validate(entries)


def test_two_store_profiles_never_share_a_precedence():
    entries = profiles.load()
    zarr2 = next(e for e in entries if e["name"] == "zarr2")
    n5 = next(e for e in entries if e["name"] == "n5")
    n5["store_run"]["root_keys"]["precedence"] = zarr2["store_run"]["root_keys"]["precedence"]
    with pytest.raises(ValueError, match="share a precedence"):
        profiles.validate(entries)


def test_the_documents_cmos_are_the_registrys():
    """Every copy of a CMO of refkv's conventions in the documents is the registry's, and each
    format's document shows its own in its declaration."""
    assert profiles.cmo_errors(profiles.load(), profiles.documents()) == []


def test_a_tagged_cmo_names_its_files_where_the_templates_put_them():
    """A convention's URLs at a version from 1 name the format's files where the templates `schema`
    and `spec` put them, at the version's tag, as the Rust core's (rust/refkv-core/src/out.rs
    `convention_urls`) and JS's (js/src/zarrify/common.ts `convention`) do: each one's test checks
    the same, so that the three agree before a version is raised."""
    for e in profiles.load():
        p, tag = e["name"], f"zarrify-{e['name']}-v3"
        cmo = profiles.cmo({**e, "version": 3})
        raw = "https://raw.githubusercontent.com/d-v-b/refkv/refs/tags"
        assert cmo["schema_url"] == f"{raw}/{tag}/{paths.template('schema', p)}"
        assert cmo["spec_url"] == f"https://github.com/d-v-b/refkv/blob/{tag}/{paths.template('spec', p)}"


def tiff() -> tuple[dict, dict[str, str]]:
    """The TIFF entry, and a set of documents of which its own is the only one."""
    e = next(e for e in profiles.load() if e["name"] == "tiff")
    return e, {TIFF: paths.of("tiff").spec.read_text(encoding="utf-8")}


def test_a_drifted_copy_is_an_error():
    e, texts = tiff()
    drifted = json.dumps({**profiles.cmo(e), "spec_url": "https://d-v-b.github.io/refkv/conventions/tif/"})
    assert profiles.cmo_errors([e], texts | {"docs/x.md": f"\n\n{drifted}"}) == [
        f"docs/x.md:3: not the CMO of tiff, which is {json.dumps(profiles.cmo(e))}"]


def test_a_copy_that_is_not_json_is_an_error():
    e, texts = tiff()
    broken = json.dumps(profiles.cmo(e)).replace('", "name"', '" "name"')
    assert profiles.cmo_errors([e], texts | {"docs/x.md": broken}) == ["docs/x.md:1: a CMO of refkv's that is not JSON"]


def test_a_copy_of_no_entry_is_an_error():
    e, texts = tiff()
    unknown = json.dumps({**profiles.cmo(e), "uuid": "00000000-0000-4000-8000-000000000000"})
    assert profiles.cmo_errors([e], texts | {"docs/x.md": unknown}) == [
        "docs/x.md:1: a CMO of refkv's whose UUID is no registry entry's"]


def test_a_declaration_without_its_cmo_is_an_error():
    e, texts = tiff()
    moved = texts[TIFF].replace("## 1. Declaration\n", "## 1. Declaration\n\n## 2. Moved\n", 1)
    assert profiles.cmo_errors([e], {TIFF: moved}) == [f"{TIFF}: its declaration (section 1) does not show its CMO"]


def test_the_entry_points_are_the_modules():
    """python/pyproject.toml's entry-point tables name every codec, data type and layout the
    modules define, and nothing else."""
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8")
    for group in profiles.ENTRY_POINTS:
        table = text.split(f'[project.entry-points."{group}"]\n', 1)[1].split("\n\n", 1)[0]
        written = {line.split(" = ")[0].strip('"') for line in table.splitlines() if not line.startswith("#")}
        assert written == {n for n, _, _ in profiles.definitions(group)} != set(), group


def _package(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, modules: dict[str, str]) -> str:
    """A package of `modules` (path under python/src: text) as profiles.py reads refkv's, and a
    pyproject.toml of empty entry-point tables."""
    src = tmp_path / "src"
    for rel, text in modules.items():
        (src / rel).parent.mkdir(parents=True, exist_ok=True)
        (src / rel).write_text(text, encoding="utf-8")
    monkeypatch.setattr(paths, "PYTHON_SRC", src)
    monkeypatch.setattr(paths, "PACKAGE", src / "refkv")
    monkeypatch.setattr(paths, "PYPROJECT", tmp_path / "pyproject.toml")
    return "\n".join(f'[project.entry-points."{group}"]\n' for group in profiles.ENTRY_POINTS)


def test_the_entry_points_are_found_wherever_their_modules_are(tmp_path, monkeypatch):
    """A module that defines a codec, a data type or a layout defines its entry point anywhere in
    the package, and each table names the module, or the directory that holds them all."""
    text = _package(tmp_path, monkeypatch, {
        "refkv/zarr/codecs/a.py": 'register_codec("refkv.a", ACodec)\n',
        "refkv/formats/b/codecs.py": 'register_codec("refkv.b", BCodec)\nregister_codec(name, CCodec)\n',
        "refkv/formats/b/types.py": 'class B:\n    _zarr_v3_name: ClassVar[str] = "b"\n',
        "refkv/formats/b/__init__.py": 'class L:\n    name = "refkv.l"\n\n    def write(self): ...\n',
        "refkv/formats/b/other.py": 'class M:\n    name = "m"\n\n\ndef f():\n    register_codec("x", X)\n',
    })
    g = profiles.GENERATED
    assert profiles.pyproject(text) == "\n".join([
        '[project.entry-points."zarr.codecs"]', f"{g} from src/refkv/: edit those, not this",
        '"refkv.a" = "refkv.zarr.codecs.a:ACodec"', '"refkv.b" = "refkv.formats.b.codecs:BCodec"', "",
        '[project.entry-points."zarr.data_type"]', f"{g} from src/refkv/formats/b/types.py: edit those, not this",
        'b = "refkv.formats.b.types:B"', "",
        '[project.entry-points."refkv.layouts"]', f"{g} from src/refkv/formats/b/__init__.py: edit those, not this",
        '"refkv.l" = "refkv.formats.b:L"', ""])


def test_an_entry_point_group_no_module_defines_is_an_error(tmp_path, monkeypatch):
    text = _package(tmp_path, monkeypatch, {"refkv/zarr/codecs/a.py": 'register_codec("refkv.a", ACodec)\n'})
    with pytest.raises(ValueError, match=r"zarr\.data_type: no module of .* defines an entry point"):
        profiles.pyproject(text)


def test_the_entry_points_end_where_the_table_does():
    """A table followed by another table, or by another's comment, with no blank line between keeps
    what follows it."""
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8")
    last = '"refkv.experimental-virtualizarr" = "refkv.layouts.virtualizarr:VirtualiZarr"\n'
    for after in ("[tool.example]", "# the extras"):
        tight = text.replace(f"{last}\n", f"{last}{after}\n")
        assert tight != text
        assert profiles.pyproject(tight) == tight


def test_an_entry_point_table_with_a_comment_inside_is_an_error():
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8")
    inside = text.replace('"refkv.grib" = ', '# a note\n"refkv.grib" = ')
    with pytest.raises(ValueError, match="not TOML once its entry points are written"):
        profiles.pyproject(inside)


def test_an_entry_point_table_that_is_missing_is_an_error():
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8").replace('[project.entry-points."zarr.codecs"]', "")
    with pytest.raises(ValueError, match="no table"):
        profiles.pyproject(text)


def test_two_entry_points_of_one_name_are_an_error(monkeypatch):
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8")
    twice = {**profiles.ENTRY_POINTS, "zarr.codecs": lambda _tree: [("a", "A"), ("a", "B")]}
    monkeypatch.setattr(profiles, "ENTRY_POINTS", twice)
    with pytest.raises(ValueError, match="share a name"):
        profiles.pyproject(text)


def test_an_entry_outside_its_profiles_directory_is_an_error(tmp_path, monkeypatch):
    entry = tmp_path / paths.template("profile", "tiff")
    entry.parent.mkdir(parents=True)
    entry.write_text(json.dumps({"name": "tif"}), encoding="utf-8")
    monkeypatch.setattr(profiles, "ROOT", tmp_path)
    with pytest.raises(ValueError, match="not in its profile's directory"):
        profiles.load()


def test_an_empty_registry_is_an_error(tmp_path, monkeypatch):
    monkeypatch.setattr(profiles, "ROOT", tmp_path)
    with pytest.raises(ValueError, match="no registry entry"):
        profiles.load()


def _workspace(between: str = '    "formats/gone/tests",\n') -> str:
    """A root pyproject.toml whose pyrefly search-path holds the markers, with `between` them."""
    return (f'[tool.pyrefly]\nsearch-path = [\n    "tools",\n    {profiles.SEARCH_PATH_BEGIN}\n{between}'
            f'    {profiles.SEARCH_PATH_END}\n]\n\n[tool.other]\nx = 1\n')


def test_the_tests_search_path_is_each_formats_tests():
    """The lines between the markers are each tests' directory given, whatever was there; the rest
    of the file is kept. The root pyproject.toml's are each format's that exists."""
    assert profiles.search_path(_workspace(), ["formats/a/tests", "formats/b-c/tests"]) == _workspace(
        '    "formats/a/tests",\n    "formats/b-c/tests",\n')
    assert profiles.search_path(_workspace(), []) == _workspace("")
    text = (ROOT / profiles.WORKSPACE_PYPROJECT).read_text(encoding="utf-8")
    written = tomllib.loads(text)["tool"]["pyrefly"]["search-path"]
    tests = profiles.searched_tests()
    assert tests != []
    assert written[-len(tests):] == tests


@pytest.mark.parametrize("mark", ["BEGIN", "END"])
def test_a_tests_search_path_without_one_of_each_marker_is_an_error(mark):
    line = f"    {getattr(profiles, f'SEARCH_PATH_{mark}')}\n"
    for text in (_workspace().replace(line, ""), _workspace().replace(line, line + line)):
        with pytest.raises(ValueError, match="not one of each marker"):
            profiles.search_path(text, [])


def test_a_tests_search_path_that_ends_before_it_starts_is_an_error():
    begin, end = f"    {profiles.SEARCH_PATH_BEGIN}\n", f"    {profiles.SEARCH_PATH_END}\n"
    swapped = _workspace("").replace(begin + end, end + begin)
    with pytest.raises(ValueError, match="before its start"):
        profiles.search_path(swapped, [])


def test_a_tests_search_path_outside_the_search_path_is_an_error():
    begin, end = f"    {profiles.SEARCH_PATH_BEGIN}\n", f"    {profiles.SEARCH_PATH_END}\n"
    outside = _workspace("").replace(begin + end, "").replace("x = 1\n", f"x = 1\nwhere = [\n{begin}{end}]\n")
    with pytest.raises(ValueError, match=r"not in \[tool\.pyrefly\]'s search-path"):
        profiles.search_path(outside, ["formats/a/tests"])
    in_a_table = _workspace("").replace(begin + end, "").replace("x = 1\n", f"x = 1\n{begin}{end}")
    with pytest.raises(ValueError, match="not TOML once"):
        profiles.search_path(in_a_table, ["formats/a/tests"])


def test_the_tests_search_path_names_the_directories_of_modules(tmp_path):
    """A format's tests' directory is on the search-path when it holds a module: not with its case
    table alone, nor with only the `__pycache__` a checkout of another branch leaves."""
    for p, files in {"a": ["test_a.py"], "b": ["cases.json"], "c": ["__pycache__/test_c.cpython-312.pyc"]}.items():
        for f in files:
            (tmp_path / paths.template("tests", p) / f).parent.mkdir(parents=True, exist_ok=True)
            (tmp_path / paths.template("tests", p) / f).write_text("", encoding="utf-8")
    assert profiles.searched_tests(tmp_path) == ["formats/a/tests"]
