"""Every profile whose parser returns a description specifies it in its own document, in a section
of Part 2 titled "The description" (`formats/<profile>/spec.md`), and every JSON Schema of a
description, `formats/<profile>/description.json`, has that section beside it. No list of the
profiles that return one is kept anywhere else: this test reads the registry and the fixtures."""

import asyncio
import json
import re
from functools import cache
from pathlib import Path
from typing import override

import jsonschema
import paths
import pytest
from helpers import accepted_fixtures

from refkv import _core
from refkv.errors import Rejected
from refkv.host.runs import parse_store_async
from refkv.host.stores import DirStore

HEADING = re.compile(r"^#{2,4} [\d.]+ The description$", re.MULTILINE)
PROFILES = sorted(e["name"] for e in json.loads(_core.registry()))


def documented(profile: str) -> bool:
    """Whether the profile's document has a section titled "The description"."""
    doc = paths.of(profile).spec
    return doc.is_file() and HEADING.search(doc.read_text()) is not None


@cache
def described() -> set[str]:
    """The profiles that return a description of some fixture they read."""
    return {p.profile for _, p in accepted_fixtures() if p.description is not None}


def test_some_profile_returns_a_description():
    """So that the test below cannot skip every profile unnoticed."""
    assert described()


@pytest.mark.parametrize("profile", PROFILES)
def test_description_is_documented(profile):
    if profile not in described():
        pytest.skip(f"{profile}'s parser returns no description of its fixtures")
    assert documented(profile), (
        f"{profile}'s parser returns a description, but formats/{profile}/spec.md has no section "
        'titled "The description"')


@pytest.mark.parametrize(("profile", "schema"), paths.each("description").items(),
                         ids=list(paths.each("description")))
def test_schema_has_section(profile, schema):
    assert documented(profile), (
        f'{paths.rel(schema)} has no section titled "The description" in {paths.template("spec", profile)}')


IGNORED = ["a//b"]  # a key a listing ignores, for its empty segment (spec/zarrify.md §1.4
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#14-store-inputs>)


class Probing(DirStore):
    """The directory of a file read as a store, whose listing has the named file alone and ignored
    IGNORED, and whose other objects are probed, from the disk."""

    def __init__(self, path: Path) -> None:
        super().__init__(str(path.parent), path.parent.as_uri() + "/")
        self.objects = {path.name: self.objects[path.name]}
        self.ignored = list(IGNORED)

    @override
    def probe(self, key: str) -> int | None:
        f = self.root / key
        if not f.is_file():
            return None
        self.objects[key] = f.stat().st_size
        return self.objects[key]


def store_runs() -> list[tuple[str, str, dict]]:
    """Each accepted fixture of a profile that has a store run (its registry entry's `store_run`),
    read by that run from a listing that ignored IGNORED: a store from its whole listing, a file as
    a store from its named file's: (the profile, the fixture's key, the run's description), of
    each run that accepts it and returns a description."""
    runs = {e["name"]: e["store_run"] for e in json.loads(_core.registry()) if e["store_run"] is not None}
    out = []
    for path, parsed in accepted_fixtures():
        if parsed.profile not in runs:
            continue
        if path.is_dir():
            store: DirStore = DirStore(str(path), path.as_uri() + "/")
            store.ignored = sorted({*store.ignored, *IGNORED}, key=str.encode)
        elif runs[parsed.profile]["form"] != "listed":
            store = Probing(path)
        else:  # a file of a profile that also reads stores of such files: no store run of its own
            continue
        try:
            run = asyncio.run(parse_store_async(store, parsed.profile))
        except Rejected:
            continue
        if run.description is not None:
            out.append((run.profile, paths.fixture_key(path), run.description))
    return out


def test_a_store_runs_description_admits_the_ignored_keys():
    """The core adds the keys a store's listing ignored to every store run's description, as its
    member `ignored` (rust/refkv-core/src/run/store.rs, `Listed`), so every profile's JSON Schema of
    a description admits it: each profile with a store run and a schema whose parser describes some
    fixture, of a store or of a file read as one, is checked."""
    schemas = paths.each("description")
    found = [(profile, key, d) for profile, key, d in store_runs() if profile in schemas]
    with_runs = {e["name"] for e in json.loads(_core.registry()) if e["store_run"] is not None}
    assert {profile for profile, _, _ in found} == with_runs & described() & set(schemas)
    refused = {}
    for profile, key, d in found:
        assert d.get("ignored") == IGNORED, key
        schema = json.loads(schemas[profile].read_text(encoding="utf-8"))
        errors = [e.message[:160] for e in jsonschema.Draft202012Validator(schema).iter_errors(d)]
        if errors:
            refused[key] = errors[0]
    assert refused == {}
