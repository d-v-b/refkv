"""The description of every PNM fixture (formats/pnm/spec.md §8.5
<https://github.com/d-v-b/refkv/blob/main/formats/pnm/spec.md#85-the-description>), compared with the
readers: valid by its JSON Schema, its header's values and its raster's range are the readers', and the
IR elements it names are the header's and the raster's, of the type and the form of
formats/pnm/source-model.md."""

import json

import jsonschema
import numpy as np
import paths
import pytest
from described import described
from test_pnm import FILES
from test_pnm_stored import read as by_reader

from refkv.build import read

SCHEMA = json.loads(paths.of("pnm").description.read_text())


@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_matches_the_readers(path):
    offset, samples = by_reader(path)
    with read(path) as parsed:
        description = parsed.description
    jsonschema.validate(description, SCHEMA)
    height, width = samples.shape[:2]
    of_header = {"magic": path.read_bytes()[:2].decode(), "width": width, "height": height,
                 "maxval": 255 if samples.dtype == np.uint8 else 65535}
    of_raster = {"samples": 3 if samples.ndim == 3 else 1, "item": samples.dtype.itemsize,
                 "raster": {"offset": offset, "bytes": samples.nbytes}}
    assert {k: v for k, v in description.items() if k not in {"comments", "elements"}} == of_header | of_raster
    d = described(path)
    (a,) = d.stored.arrays
    (row,) = d.rows[0]
    assert description["elements"] == {"header": a.element, "data": row["element"]}
    assert d.ir.type(a.element) == f"ascii[{offset}]"
    form = json.loads(d.ir.form(row["element"]) or "null")
    assert form["geometry"] == {"maxval": description["maxval"], "samples": description["samples"]}
    assert form.get("codec") == ({"endian": "big"} if description["item"] > 1 else None)
    assert form["recipe"] == [["src", 0, None]]
