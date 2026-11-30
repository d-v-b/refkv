"""Checks the browser HDF4 zarrifier's output against pyhdf, the HDF4 library's binding.

Each fixtures/hdf4/*.hdf, or each `.hdf` file of a directory given (a corpus, such as GDAL's HDF4
samples, https://download.osgeo.org/gdal/data/hdf4/, or the HDF4 library's test files, `*.hdf` in
https://github.com/HDFGroup/hdf4), is served over local HTTP and zarrified by
js/conformance/zarrify.ts (the browser code, run under Node). Every dataset the SD interface lists
must be presented with the values, shape, dimension names and attributes pyhdf reads, or listed with
a reason (python/tests/ir/hdf4_oracle.py; of the fixtures, the reasons their generator plants), and
the archive must reference the whole file under refkv_source, byte for byte (spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>).
`hdf4_reject_*` files must be rejected. A note gives what a corpus file leaves out, by reason.

Usage: uv run python js/test/hdf4/verify.py [<dir of .hdf files>]
"""

from __future__ import annotations

import sys
from collections import Counter
from pathlib import Path

import zarr

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths

HERE = Path(__file__).parent
sys.path.insert(0, str(paths.PYTHON_TESTS / "ir"))
from hdf4_oracle import UNPRESENTED, nodes, own, problems  # noqa: E402

import refkv.zarr  # noqa: E402

sys.path.insert(0, str(HERE.parent))
from verify_common import LOOPBACK_SOURCES, run, serve, source_problems  # noqa: E402


def problems_of(path: Path, out: Path, corpus: bool) -> tuple[list[str], str]:
    root = zarr.open_group(refkv.zarr.open(str(out), policy=LOOPBACK_SOURCES), mode="r", zarr_format=3)
    found = problems(path, root, None if corpus else UNPRESENTED.get(path.name, {}))
    left = Counter(u["reason"] for _, n in nodes(root) for u in own(n).get("unpresented", []))
    arrays = sum(isinstance(n, zarr.Array) for _, n in nodes(root))
    note = f"{arrays} arrays" + (f", not presented: {dict(sorted(left.items()))}" if left else "")
    return found + source_problems(out, path), note


def main(directory: Path, corpus: bool) -> int:
    paths = sorted(directory.glob("*.hdf"))
    return run(paths, lambda path, out, _: problems_of(path, out, corpus), url=serve(paths), width=60)


if __name__ == "__main__":
    given = len(sys.argv) > 1
    sys.exit(main(Path(sys.argv[1]) if given else paths.of("hdf4").fixtures, corpus=given))
