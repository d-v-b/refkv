"""Each format's source-metadata module: the format's file of the kind `source_metadata` of
tools/paths.py, from which tools/generate_schemas.py writes the format's schema (that module says
what one defines).

A module reads another format's through `of` as well (`source_metadata.of("mp3").ID3V2`), so that
the fragments two formats' schemas share stay in the module of the format that defines them, and
no list names them.
"""

from __future__ import annotations

import functools
import importlib.util
import sys
from types import ModuleType

import paths


@functools.cache
def of(p: str) -> ModuleType:
    """The source-metadata module of the format `p`, loaded once."""
    file = paths.of(p).source_metadata
    name = f"{__name__}.{paths.module(p)}"
    spec = importlib.util.spec_from_file_location(name, file)
    if spec is None or spec.loader is None:
        raise ImportError(f"{paths.rel(file)}: not a Python module", name=name, path=str(file))
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module
