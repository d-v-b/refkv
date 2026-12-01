"""Every profile whose parser returns a description specifies it in its own document, in a section
of Part 2 titled "The description" (`formats/<profile>/spec.md`), and every JSON Schema of a
description, `formats/<profile>/description.json`, has that section beside it. No list of the
profiles that return one is kept anywhere else: this test reads the registry and the fixtures."""

import json
import re
from functools import cache

import jsonschema
import paths
import pytest
from helpers import accepted_fixtures

from refkv import _core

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


def listed() -> list[tuple[str, dict, dict]]:
    """Each description of a run a store's listing may feed, of a fixture its profile accepts, whose
    profile has a description's JSON Schema: (its fixture's key, the description, the schema). A
    run is a store run when its input is a store (a directory) or a file read as one, whose
    description names the named file's key (`named_key`)."""
    out = []
    for path, parsed in accepted_fixtures():
        schema = paths.of(parsed.profile).description
        d = parsed.description
        if d is None or not schema.is_file():
            continue
        d = json.loads(d) if isinstance(d, str) else d
        if path.is_dir() or "named_key" in d:
            out.append((paths.fixture_key(path), d, json.loads(schema.read_text(encoding="utf-8"))))
    return out


def test_a_store_runs_description_admits_the_ignored_keys():
    """The core adds the keys a store's listing ignored to a store run's description, as its member
    `ignored` (rust/refkv-core/src/run/store.rs, `Listed`), so every profile's JSON Schema of a
    store run's description admits it, whether or not its fixtures' listings ignore any."""
    found = listed()
    assert found
    refused = {}
    for key, d, schema in found:
        with_keys = d | {"ignored": d.get("ignored", ["a//b"])}
        errors = [e.message[:160] for e in jsonschema.Draft202012Validator(schema).iter_errors(with_keys)]
        if errors:
            refused[key] = errors[0]
    assert refused == {}
