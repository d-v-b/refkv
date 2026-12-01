"""The profile registry, formats/<name>/profile.json (one file per profile), as the Rust
core holds it (`refkv._core.registry` gives it): its entries, by name; and the facts of the
zarrification conventions it declares (spec/conventions.md §2
<https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>): the source metadata
node, the convention's property, each profile's convention and its Convention Metadata Object."""

import json
from collections.abc import Mapping

from refkv import _core
from refkv._narrow import JSON, integer, mapping, sequence, string

__all__ = ["BESIDE", "CASE", "CONVENTION_KEY", "ON_DEMAND", "PROFILES", "REGISTRY", "SOURCE_NODE", "STORE_RUN", "UUIDS",
           "convention"]

REGISTRY: tuple[Mapping[str, JSON], ...] = tuple(
    mapping(e, "registry entry") for e in sequence(json.loads(_core.registry()), "registry"))


def _run_beside(e: Mapping[str, JSON]) -> Mapping[str, JSON] | None:
    """An entry's store run, if it reads a file with the files beside it."""
    run = e["store_run"]
    return None if run is None or mapping(run, "store run")["form"] == "listed" else mapping(run, "store run")


_BESIDE = {string(e["name"], "name"): (e, run) for e in REGISTRY if (run := _run_beside(e)) is not None}
# The file profiles whose input is read with the files beside it, as a store run that probes for
# them: (the format's title, the named file) as a rejection names them.
BESIDE: dict[str, tuple[str, str]] = {
    name: (string(e["title"], "title"), string(run["named"], "named")) for name, (e, run) in _BESIDE.items()}
# Those of them that read a file with the files beside it only when it names some, or for some of
# their files (spec/zarrify.md §1.9
# <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#19-sources-beside-the-input>):
# a file run finds out, and starts over (`refkv.host.runs.NamesSiblingsError`).
ON_DEMAND = frozenset(name for name, (_, run) in _BESIDE.items() if run["form"] == "on_demand")
# Those whose writers name files in another case than they have (the same section's **Case**).
CASE = frozenset(name for name, (_, run) in _BESIDE.items() if run.get("case") is True)


def _listed(e: Mapping[str, JSON]) -> bool:
    run = e["store_run"]
    return run is not None and mapping(run, "store run")["form"] == "listed"


_LISTED = {string(e["name"], "name") for e in REGISTRY if _listed(e)}
# The store format of the core that runs each store profile: its own listed store run, or, for a
# profile of a family that no keys choose (OME-Zarr), the run of the profile whose reading chooses
# it (Zarr v2's), which decides between them (the registry's `chosen_by`).
STORE_RUN: dict[str, str] = {
    name: name if name in _LISTED else string(e["chosen_by"], "chosen_by")
    for e in REGISTRY
    if (name := string(e["name"], "name")) in _LISTED or e["chosen_by"] in _LISTED}


SOURCE_NODE = "refkv_source"  # the source metadata node (spec/conventions.md §2 <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>)


# The zarrification conventions (conventions §2
# <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>): one per profile, each
# with its fixed UUID, its current version and its name in the description, from the registry.
CONVENTION_KEY = "refkv_zarrified"
PROFILES = {string(e["name"]): (string(e["uuid"]), integer(e["version"]), string(e["title"])) for e in REGISTRY}
UUIDS = frozenset(uuid for uuid, _, _ in PROFILES.values())


def convention(profile: str) -> dict[str, object]:
    """The Convention Metadata Object of a profile's convention (conventions §2
    <https://github.com/d-v-b/refkv/blob/main/spec/conventions.md#2-attributes>), as the Rust core
    writes it at a root (rust/refkv-core/src/out.rs `convention`): the one place its URLs are built."""
    attributes = json.loads(_core.coding("declare", json.dumps(
        {"profile": profile, "url": "", "own": None, "attributes": {}})))
    (cmo,) = attributes["zarr_conventions"]
    return dict(cmo)
