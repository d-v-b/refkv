"""Each format's source-metadata module: the format's file of the kind `source_metadata` of
tools/paths.py, from which tools/generate_schemas.py writes the format's schema (that module says
what one defines).

A module reads another format's through `of` as well (`source_metadata.of("mp3").ID3V2`), so that
the fragments two formats' schemas share stay in the module of the format that defines them, and
no list names them. What it reads is not typed (a module's attributes): `just schemas-check`, which
runs every module, finds a name that is not there.
"""

from __future__ import annotations

import importlib.util
import sys
from types import ModuleType

import paths

_LOADING: set[str] = set()  # the modules being run, so that a cycle of them fails at once


def of(p: str) -> ModuleType:
    """The source-metadata module of the format `p`, run once (a later call returns it): as an
    import does, a module that fails is not kept, and a cycle of modules fails."""
    file = paths.of(p).source_metadata
    name = f"{__name__}.{paths.module(p)}"
    if name in _LOADING:
        raise ImportError(f"{p}'s source-metadata module, read again while it runs (a cycle of source-metadata "
                          "modules)", name=name, path=str(file))
    if (done := sys.modules.get(name)) is not None:
        return done
    spec = importlib.util.spec_from_file_location(name, file)
    if spec is None or spec.loader is None:
        raise ImportError(f"{p}'s source-metadata module, {file}: not a Python module", name=name, path=str(file))
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    _LOADING.add(name)
    try:
        spec.loader.exec_module(module)
    except BaseException:
        del sys.modules[name]
        raise
    finally:
        _LOADING.discard(name)
    return module
