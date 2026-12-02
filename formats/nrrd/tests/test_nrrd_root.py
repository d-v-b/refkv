"""The root of every accepted NRRD input against pynrrd's header, placed here independently of the
zarrifiers: each header axis's image axis from pynrrd's `kinds` and `space directions`
(formats/nrrd/spec.md §4.1 <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>),
the scales and the translation (§4.3
<https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#43-scales-units-and-position>), and
every field and key/value pair pynrrd reads, the same text or the same numbers (§5.1
<https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#51-the-root>). test_nrrd.py compares
the array with pynrrd's by the root's axes, which this test holds to pynrrd's."""

from __future__ import annotations

import math
import re

import nrrd
import numpy as np
import pytest
from test_nrrd import INPUTS, pynrrd_read, zarrified
from zarr.core.metadata import ArrayV3Metadata

from refkv._narrow import JSON, at, mapping, sequence, string

pytestmark = pytest.mark.filterwarnings("ignore:Duplicate header field")

# pynrrd's field names, as the NRRD format names each field (its alternate forms)
ALIASES = {"blocksize": "block size", "oldmin": "old min", "oldmax": "old max", "datafile": "data file",
           "lineskip": "line skip", "byteskip": "byte skip", "sampleunits": "sample units", "axismins": "axis mins",
           "axismaxs": "axis maxs", "centerings": "centers"}
FIELDS = {"dimension", "type", "block size", "encoding", "endian", "content", "min", "max", "old min", "old max",
          "data file", "line skip", "byte skip", "number", "sample units", "sizes", "spacings", "thicknesses",
          "axis mins", "axis maxs", "centers", "labels", "units", "kinds", "space", "space dimension", "space units",
          "space origin", "space directions", "measurement frame"}
SPATIAL = {"domain", "space"}


def numbers(text: str) -> list[float]:
    """The numbers of a descriptor, in order, `nan` and `inf` included (vectors' parentheses and
    commas, and `none`, left out)."""
    return [float(w) for w in re.split(r"[\s,()]+", text) if w and w.lower() != "none"]


def same_numbers(a: list[float], b: list[float]) -> bool:
    return len(a) == len(b) and all(x == y or (math.isnan(x) and math.isnan(y)) for x, y in zip(a, b, strict=True))


def flat(v: object) -> list[float]:
    """pynrrd's value of a numeric field as a flat list (a vector `none` is a row of NaNs, which
    the text writes as `none`)."""
    if isinstance(v, np.ndarray):
        return [float(x) for row in np.atleast_2d(v) if not np.all(np.isnan(row)) or v.ndim == 1 for x in np.ravel(row)]
    return [float(v)] if isinstance(v, (int, float)) else []


def field_problems(header: dict, own: dict) -> list[str]:
    """Every field and key/value pair pynrrd reads, against the root's: pynrrd strips a pair's
    spaces and leaves its escapes, which the NRRD format keeps and reads."""
    problems = []
    fields = mapping(own["fields"])
    pairs = mapping(own["key_values"])
    seen = set()
    for name, value in header.items():
        f = ALIASES.get(name, name)
        if f not in FIELDS:
            mine = next((string(v) for k, v in pairs.items() if k.strip() == name), None)
            escaped = None if mine is None else mine.replace("\\", "\\\\").replace("\n", "\\n").strip()
            if escaped != str(value):
                problems.append(f"key {name!r}: {mine!r} != pynrrd's {value!r}")
            continue
        seen.add(f)
        text = fields.get(f)
        if not isinstance(text, str):
            problems.append(f"field {f!r} missing")
            continue
        if isinstance(value, str):
            if text != value:
                problems.append(f"field {f!r}: {text!r} != pynrrd's {value!r}")
        elif isinstance(value, list):  # quoted strings, or kinds
            got = re.findall(r'"((?:[^"\\]|\\.)*)"', text) if '"' in text else text.split()
            if [g.replace('\\"', '"') for g in got] != value:
                problems.append(f"field {f!r}: {got} != pynrrd's {value}")
        elif not same_numbers(numbers(text), flat(value)):
            problems.append(f"field {f!r}: {text!r} != pynrrd's {value!r}")
    if extra := set(fields) - seen:
        problems.append(f"fields {sorted(extra)} that pynrrd does not read")
    return problems


def placement(header: dict) -> tuple[list[str], dict[str, float], dict[str, float] | None]:
    """Each axis's image axis (fastest first), each image axis's scale, and the translation when
    the orientation is axis-aligned, from pynrrd's header (formats/nrrd/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#41-the-array>, §4.3
    <https://github.com/d-v-b/refkv/blob/main/formats/nrrd/spec.md#43-scales-units-and-position>)."""
    n = int(header["dimension"])
    kinds = [k.lower() for k in header.get("kinds", ["???"] * n)]
    dirs = header.get("space directions")
    roles = []
    for i in range(n):
        if kinds[i] in SPATIAL:
            roles.append("space")
        elif kinds[i] == "time":
            roles.append("time")
        elif kinds[i] not in ("???", "none"):
            roles.append("channel")
        else:
            roles.append("channel" if dirs is not None and np.all(np.isnan(dirs[i])) else "space")
    spatial = iter("xyz")
    names = [{"time": "t", "channel": "c"}.get(r) or next(spatial) for r in roles]
    spacings = header.get("spacings", [math.nan] * n)

    def valid(v: float) -> float | None:
        return float(v) if math.isfinite(v) and v > 0 else None

    aligned = dirs is not None and all(
        not np.all(np.isnan(dirs[i])) and "xyz".index(names[i]) < len(dirs[i])
        and all((dirs[i][k] > 0) if k == "xyz".index(names[i]) else dirs[i][k] == 0 for k in range(len(dirs[i])))
        for i in range(n) if names[i] in "xyz")
    scale, translation = {}, None
    for i, a in enumerate(names):
        if a in "xyz" and dirs is not None and not np.all(np.isnan(dirs[i])):
            s = valid(dirs[i]["xyz".index(a)]) if aligned else valid(math.sqrt(sum(c * c for c in dirs[i])))
        elif a == "c":
            s = None
        else:
            s = valid(spacings[i])
        scale[a] = s if s is not None else 1
    origin = header.get("space origin")
    if aligned and origin is not None and np.all(np.isfinite(origin)):
        translation = {a: (float(origin["xyz".index(a)]) if a in "xyz" else 0) for a in names}
    return names, scale, translation


@pytest.mark.parametrize("path", INPUTS, ids=lambda p: p.name)
def test_the_root_is_pynrrds_header(path, tmp_path, monkeypatch):
    """The root's `axes` are the image axes placed from pynrrd's header, and the array's
    dimension names those axes; the image's scale and translation are those the header gives;
    and the root's `fields` and `key_values` are pynrrd's, no field more."""
    # a repeated key, which NRRD allows (its last value counts)
    monkeypatch.setattr(nrrd.reader, "ALLOW_DUPLICATE_FIELD", True)
    _, header = pynrrd_read(path, tmp_path)
    _, root = zarrified(path)
    metadata = root.get_array("0").metadata
    assert isinstance(metadata, ArrayV3Metadata)
    names = [str(n) for n in metadata.dimension_names or []]
    axes, scale, translation = placement(header)
    assert sorted(names) == sorted(axes)
    own = mapping(at(root.attrs, "refkv_zarrified", "nrrd"))
    assert list(sequence(own["axes"])) == axes
    dataset = at(root.attrs, "ome", "multiscales", 0, "datasets", 0)
    transforms: list[JSON] = list(sequence(at(dataset, "coordinateTransformations")))
    assert at(transforms[0], "scale") == [scale[a] for a in names]
    got = at(transforms[1], "translation") if len(transforms) > 1 else None
    assert got == (None if translation is None else [translation[a] for a in names])
    assert field_problems(header, dict(own)) == []
