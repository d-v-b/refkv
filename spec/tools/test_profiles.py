"""The profile registry (formats/<name>/profile.json) and what derives from it (profiles.py)."""

import json
import re
from pathlib import Path

import profiles
import pytest

ROOT = Path(__file__).resolve().parents[2]


def test_the_derived_files_are_current():
    assert profiles.stale() == []


def test_every_profile_has_its_documents():
    """Each entry has its convention document, whose header states the registry's version and
    UUID, with its schema and (a profile's) its Part 2, the profile, whose heading is numbered after
    Part 1; a profile has its rules schema and fixtures."""
    for e in profiles.load():
        doc = ROOT / "spec" / "zarrify" / f"{e['name']}.md"
        text = doc.read_text(encoding="utf-8")
        assert re.search(rf"^Convention version: {e['version']} .*UUID: `{e['uuid']}`", text, re.MULTILINE), doc
        assert (ROOT / "spec" / "zarrify" / e["name"] / "schema.json").is_file(), doc
        if e["kind"] == "layout":
            assert "# Part 2. The profile" not in text, doc
            continue
        part1 = text[: text.index("\n# Part 2. The profile")]
        last = max(int(n) for n in re.findall(r"^## (\d+)\. ", part1, re.MULTILINE))
        assert profiles.profile_heading(e)[0] == str(last + 1), doc
        module = e["name"].replace("-", "_")
        assert (ROOT / "rust" / "refkv-core" / "src" / "formats" / module / "schema.json").is_file(), doc
        assert (ROOT / "fixtures" / e["name"]).is_dir(), doc


def test_the_registry_is_validated():
    for bad, message in (({"kind": "image"}, "is not one of"), ({"sniff": "10"}, "signature"),
                         ({"kind": "store", "suffixes": []}, "signature"), ({"suffixes": []}, "suffixes"),
                         ({"uuid": "x"}, "not a UUID"), ({"name": "Tiff"}, "not a profile name"),
                         ({"chosen_by": "tiff"}, "names the profile that chooses it"),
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


def tiff() -> tuple[dict, dict[str, str]]:
    """The TIFF entry, and a set of documents of which its own is the only one."""
    e = next(e for e in profiles.load() if e["name"] == "tiff")
    return e, {"spec/zarrify/tiff.md": (ROOT / "spec" / "zarrify" / "tiff.md").read_text(encoding="utf-8")}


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
    moved = texts["spec/zarrify/tiff.md"].replace("## 1. Declaration\n", "## 1. Declaration\n\n## 2. Moved\n", 1)
    assert profiles.cmo_errors([e], {"spec/zarrify/tiff.md": moved}) == [
        "spec/zarrify/tiff.md: its declaration (section 1) does not show its CMO"]


def test_the_entry_points_are_the_modules():
    """python/pyproject.toml's entry-point tables name every codec, data type and layout the
    modules define, and nothing else."""
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8")
    for group, (_, found) in profiles.ENTRY_POINTS.items():
        table = text.split(f'[project.entry-points."{group}"]\n', 1)[1].split("\n\n", 1)[0]
        written = {line.split(" = ")[0].strip('"') for line in table.splitlines() if not line.startswith("#")}
        assert written == {n for n, _ in found()} != set(), group


def test_the_entry_points_end_where_the_table_does():
    """A table followed by another table, or by another's comment, with no blank line between keeps
    what follows it."""
    text = (ROOT / profiles.PYPROJECT).read_text(encoding="utf-8")
    last = '"refkv.virtualizarr" = "refkv.zarrify.layouts.virtualizarr:VirtualiZarr"\n'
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
    twice = {**profiles.ENTRY_POINTS, "zarr.codecs": ("x", lambda: [("a", "m:A"), ("a", "m:B")])}
    monkeypatch.setattr(profiles, "ENTRY_POINTS", twice)
    with pytest.raises(ValueError, match="share a name"):
        profiles.pyproject(text)


def test_an_entry_outside_its_profiles_directory_is_an_error(tmp_path, monkeypatch):
    (tmp_path / "tiff").mkdir()
    (tmp_path / "tiff" / "profile.json").write_text(json.dumps({"name": "tif"}), encoding="utf-8")
    monkeypatch.setattr(profiles, "REGISTRY_DIR", tmp_path)
    with pytest.raises(ValueError, match="not in its profile's directory"):
        profiles.load()


def test_an_empty_registry_is_an_error(tmp_path, monkeypatch):
    monkeypatch.setattr(profiles, "REGISTRY_DIR", tmp_path)
    with pytest.raises(ValueError, match="no registry entry"):
        profiles.load()
