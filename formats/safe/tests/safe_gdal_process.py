"""GDAL, through rasterio, in a process of its own, for test_safe_gdal.py: of each band file, the
image GDAL's JP2OpenJPEG driver decodes and the georeferencing it reads of its GML-in-JP2.
(GDAL's libraries and imagecodecs' do not share a process: python/tests/ir/rasterio_process.py
says why.)

`python safe_gdal_process.py` takes, as JSON on its standard input, a list of
`{"path", "offset", "length"}`, each a JP2 file held in a range of a file, and writes to its
standard output an `.npz` archive of each one's image (`image_<i>`, its bands first) and, in
`about`, a JSON list of each one's `transform` (GDAL's geotransform's first six terms, as rasterio
gives them), `epsg` (its CRS's EPSG code, or None), `width` and `height`."""

import io
import json
import sys

import numpy as np
import rasterio
from rasterio.io import MemoryFile

# GDAL's other JPEG 2000 drivers, which it would try before OpenJPEG
SKIP = "JP2KAK JP2ECW JP2MrSID JP2Lura"


def read(requests: list[dict]) -> dict[str, np.ndarray]:
    out: dict[str, np.ndarray] = {}
    about = []
    with rasterio.Env(GDAL_SKIP=SKIP):
        for i, r in enumerate(requests):
            with open(r["path"], "rb") as f:
                f.seek(r["offset"])
                data = f.read(r["length"])
            with MemoryFile(data) as memory, memory.open(driver="JP2OpenJPEG") as image:
                out[f"image_{i}"] = image.read()
                about.append({"transform": list(image.transform)[:6],
                              "epsg": None if image.crs is None else image.crs.to_epsg(),
                              "width": image.width, "height": image.height})
    out["about"] = np.array(json.dumps(about))
    return out


if __name__ == "__main__":
    done = read(json.load(sys.stdin))
    archive = io.BytesIO()
    np.savez(archive, allow_pickle=False, **done)
    sys.stdout.buffer.write(archive.getvalue())
