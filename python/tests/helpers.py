"""Helpers shared by the test modules (a plain module: test modules import it, not conftest)."""

from functools import cache
from pathlib import Path
from urllib.parse import quote

import corpus
import paths
import xarray as xr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore
from virtualizarr import open_virtual_dataset
from virtualizarr.parsers import HDFParser

from refkv import ReferenceStore
from refkv.build import NoIrError, Parsed, read
from refkv.errors import Rejected
from refkv.uri import file_uri
from refkv.zarrify import zarrify as zarrify_input


@cache
def accepted_fixtures() -> tuple[tuple[Path, Parsed], ...]:
    """Each fixture directly in a fixture directory (conformance/corpus.py's `top_level`) that a
    profile accepts, with what `read` made of it, closed (its profile, IR and description stay
    readable): read once a session, for the tests that check something of every fixture. A fixture
    directory holds files of other profiles too, such as an ND2 file's NumPy sidecars, so a test
    groups them by `Parsed.profile`."""
    out = []
    for key in corpus.top_level():
        if corpus.rejected(key):
            continue
        path = paths.fixture(key.removesuffix("/"))
        try:
            with read(str(path)) as p:
                out.append((path, p))
        except (Rejected, NoIrError):  # a fixture its profile refuses, or an input with no IR
            continue
    return tuple(out)


def fixture_url(key: str) -> str:
    """The URL that names the fixture `key` (`<directory>/<path>`, a store's ending in `/`) in the
    outputs the tests of every input share (`zarrified_fixture`): its segments percent-encoded, as
    a `file:` URL's are, so that a name with a space is a valid URI reference."""
    return f"https://data.test/{quote(key)}"


@cache
def zarrified_fixture(key: str) -> ReferenceStore | str:
    """What `refkv.zarrify.zarrify` makes of the fixture `key` (`<directory>/<path>`, a store's
    ending in `/`), read from its path (a store's without the `/`) and named by
    `fixture_url(key)`, without checksums; or, when a profile rejects it, `Rejected: <message>`.
    Zarrified once a session, for the tests that check something of the output of every input of
    the corpus (conformance/corpus.py) or of every accepted fixture: each would otherwise zarrify
    the corpus again. A refusal is kept as its message, not as the exception, whose traceback holds
    the run's frames and so the files it mapped, hundreds of them over the corpus."""
    try:
        return zarrify_input(str(paths.fixture(key.removesuffix("/"))), url=fixture_url(key))
    except Rejected as e:
        return f"Rejected: {e}"


def zarrify(path, loadable_variables=("time", "lat", "lon")) -> xr.Dataset:
    registry = ObjectStoreRegistry({"file://": LocalStore()})
    return open_virtual_dataset(
        url=file_uri(path),
        registry=registry,
        parser=HDFParser(),
        loadable_variables=list(loadable_variables),
    )
