"""SAFE products read back through the archive, against GDAL, the reference reader (rasterio's
JP2OpenJPEG driver, in a process of its own: safe_gdal_process.py), and against the product's own
bytes. Of every accepted fixture, in the directory form and in the zip form:

- every band array, read whole through refkv.zarr and zarr-python (with `imagecodecs_jpeg2k`),
  is the image GDAL decodes of its band file (formats/safe/spec.md §4
  <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#4-arrays>), and its resolution
  group's `spatial:transform`, `spatial:shape` and `proj:code` are GDAL's geotransform, size and
  CRS of the band file; and each `proj:wkt2` is the CRS of its `proj:code`, as pyproj defines it
  (§5 <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#5-georeferencing-geozarr>);
- the archive keeps the product's bytes (§6.4
  <https://github.com/d-v-b/refkv/blob/main/formats/safe/spec.md#64-reconstruction>): a zip file
  referenced whole; a directory's every object referenced whole, byte for byte (its folder markers
  included), with its empty objects and empty directories listed under `refkv_source`;
- each band file ends with the codestream rebuilt from its array's chunks and `siz`: `FF 4F`,
  the SIZ segment, a chunk's main header after its SIZ, each tile's tile-part with its `Isot`
  restored, and `FF D9`."""

import base64
import io
import json
import re
import struct
import subprocess
import sys
from functools import cache
from pathlib import Path

import numpy as np
import pytest
import zarr
from ir_helpers import assert_references_the_file, store_source_problems
from outputs import zarrified as zarrify  # the profile output, not the store
from pyproj import CRS
from test_safe_stored import INPUTS, band_files

import refkv.zarr
from refkv._narrow import ndarray

GDAL = Path(__file__).with_name("safe_gdal_process.py")
# a band array's path: under its resolution group
BAND = re.compile(r"r[0-9]+m/")


@cache
def gdal_reads() -> dict[tuple[Path, str], tuple[np.ndarray, dict]]:
    """Each band file of every accepted product, by the product's path and the file's key: the
    image GDAL decodes (its bands first) and the georeferencing it reads (safe_gdal_process.py,
    run once for them all)."""
    bands = [((path, key), file, start, data)
             for path in INPUTS for key, (file, start, data) in band_files(path).items()]
    requests = [{"path": str(path if file is None else path / file), "offset": start, "length": len(data)}
                for (path, _), file, start, data in bands]
    done = subprocess.run([sys.executable, str(GDAL)], input=json.dumps(requests).encode(), capture_output=True,
                          check=True)
    with np.load(io.BytesIO(done.stdout)) as arrays:
        about = json.loads(str(arrays["about"]))
        return {at: (arrays[f"image_{i}"], about[i]) for i, (at, _, _, _) in enumerate(bands)}


def documents(out) -> dict[str, dict]:
    return {k: json.loads(v) for k, v in out.bytes_entries.items() if k.endswith("zarr.json")}


def band_arrays(docs: dict[str, dict]) -> list[str]:
    return sorted(k.removesuffix("/zarr.json") for k, d in docs.items()
                  if d.get("node_type") == "array" and BAND.match(k))


def empty_dirs(root: Path) -> list[str]:
    """The directories the folder markers of the product at the directory `root` name (`d_$folder$`)
    that hold no object and no other such directory: those `refkv_source` lists as empty."""
    keys = [p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()]
    dirs = {k.removesuffix("_$folder$") for k in keys if k.endswith("_$folder$") and not k.endswith("/_$folder$")
            and k != "_$folder$"}
    return sorted(d for d in dirs if not any(k.startswith(d + "/") for k in [*keys, *dirs]))


@pytest.mark.parametrize("path", INPUTS, ids=lambda p: p.name)
def test_every_band_array_and_its_georeferencing_are_what_gdal_reads(path):
    _, out = zarrify(str(path))
    docs = documents(out)
    arrays = band_arrays(docs)
    assert arrays
    gdal = gdal_reads()
    hierarchy = refkv.zarr.store(out.to_store())
    for array in arrays:
        group = docs[array.split("/")[0] + "/zarr.json"]["attributes"]
        image_file = docs[f"{array}/zarr.json"]["attributes"]["refkv_zarrified"]["safe"]["IMAGE_FILE"]
        image, about = gdal[path, image_file + ".jp2"]
        got = ndarray(zarr.open_array(hierarchy, path=array, mode="r", zarr_format=3)[...])
        if got.ndim == 2:
            got = got[None]
        assert got.dtype == image.dtype, array
        assert got.shape == image.shape, array
        assert np.array_equal(got, image), array
        assert group["spatial:transform"] == about["transform"], array
        assert group["spatial:shape"] == [about["height"], about["width"]], array
        assert about["epsg"] is not None, array
        assert group["proj:code"] == f"EPSG:{about['epsg']}", array
    for key, d in docs.items():
        a = d.get("attributes", {})
        if "proj:wkt2" in a:
            assert CRS.from_wkt(a["proj:wkt2"]).equals(CRS.from_user_input(a["proj:code"])), key


@pytest.mark.parametrize("path", [p for p in INPUTS if p.is_file()], ids=lambda p: p.name)
def test_a_zip_file_is_referenced_whole(path, tmp_path):
    _, out = zarrify(str(path))
    assert not out.store
    assert_references_the_file(out, path.read_bytes(), tmp_path)


@pytest.mark.parametrize("path", [p for p in INPUTS if p.is_dir()], ids=lambda p: p.name)
def test_every_object_of_a_directory_is_kept(path, tmp_path):
    """Each object, its folder markers included, is referenced whole by a url source that pins its
    size and kept byte for byte, and the empty objects and empty directories are listed."""
    _, out = zarrify(str(path))
    assert out.store
    assert store_source_problems(out, path, tmp_path, empty_dirs=empty_dirs(path)) == []


@pytest.mark.parametrize("path", INPUTS, ids=lambda p: p.name)
def test_each_band_file_ends_with_the_codestream_its_chunks_rebuild(path):
    _, out = zarrify(str(path))
    docs = documents(out)
    store = out.to_store()
    bands = band_files(path)
    for array in band_arrays(docs):
        d = docs[f"{array}/zarr.json"]
        band = d["attributes"]["refkv_zarrified"]["safe"]
        chunk_keys = sorted(store.list(array + "/c/"),
                            key=lambda n: tuple(int(x) for x in n.split("/c/")[1].split("/")))
        cols = -(-d["shape"][-1] // d["chunk_grid"]["configuration"]["chunk_shape"][-1])
        parts = [b"\xff\x4f", base64.b64decode(band["siz"])]
        rest = None
        for key in chunk_keys:
            c = store.get(key)
            assert c is not None, key
            *_, v, u = (int(x) for x in key.split("/c/")[1].split("/"))
            lsiz = struct.unpack_from(">H", c, 4)[0]
            sot = c.index(b"\xff\x90\x00\x0a", 4 + lsiz)
            if rest is None:
                rest = c[4 + lsiz : sot]
                parts.append(rest)
            assert c[4 + lsiz : sot] == rest, f"{key}: the main header differs from the band's other chunks"
            psot = struct.unpack_from(">I", c, sot + 6)[0]
            parts.append(c[sot : sot + 4] + struct.pack(">H", v * cols + u) + c[sot + 6 : sot + psot])
        parts.append(b"\xff\xd9")
        assert bands[band["IMAGE_FILE"] + ".jp2"][2].endswith(b"".join(parts)), array
