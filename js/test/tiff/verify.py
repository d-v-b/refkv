"""Checks the browser TIFF zarrifier against tifffile.

Each supported fixture in fixtures/tiff/ (or, given as an argument,
another directory) is zarrified by js/conformance/zarrify_file.ts (the browser code, run under Node). The archive is
then read by the reference reader (python/src/refkv) and zarr-python, and every
pyramid level must equal what tifffile reads from the TIFF directly, and the archive must
reference the whole file under refkv_source, byte for byte (spec/zarrify.md §1.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#11-output-and-equivalence>). The
unsupported fixtures must be refused.

Usage: uv run python js/test/tiff/verify.py [<fixture directory>]
"""

from __future__ import annotations

import json
import logging
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
import tifffile
import zarr

import refkv.zarr
from refkv._narrow import at, mapping, ndarray, sequence, string

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))  # js/test, for verify_common
from verify_common import FILE_SOURCES, source_problems, tiff_page

logging.getLogger("tifffile").setLevel(logging.CRITICAL)  # its warnings on the odd fixtures

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools"))
import paths  # noqa: E402

FIXTURES = paths.of("tiff").fixtures
CLI = ["node", str(paths.JS_CONFORMANCE / "zarrify_file.ts")]
AXIS = {"T": "t", "C": "c", "S": "c", "Z": "z", "Y": "y", "X": "x"}


def expected_levels(path: Path, group: zarr.Group) -> list[tuple[np.ndarray, str]]:
    with tifffile.TiffFile(path) as tf:
        series = tf.series[0]
        if path.name.startswith("svs_like"):
            return [(tf.pages[i].asarray(), "YX") for i in (0, 2)]
        if path.suffix == ".ndpi":
            # the levels: pages with a positive magnification (65421), but those the output says
            # it left out, one level per magnification, and its planes by focal offset (65424)
            own = mapping(mapping(group.attrs["refkv_zarrified"]).get("ndpi", {}))
            left_out = {at(e, "ifd") for e in sequence(own.get("LeftOut", []))}
            by_magnification: dict[float, list] = {}
            for i, p in enumerate(map(tiff_page, tf.pages)):
                if p.tags[65421].value > 0 and i not in left_out:
                    by_magnification.setdefault(p.tags[65421].value, []).append(p)
            levels = []
            for pages in by_magnification.values():
                ordered = sorted(pages, key=lambda p: p.tags[65424].value) if len(pages) > 1 else pages
                # a single channel (JPEG XR's grayscale) is the c axis of length 1
                arrays = [a if a.ndim == 3 else a[..., None] for a in (p.asarray() for p in ordered)]
                levels.append((np.stack(arrays), "ZYXS") if len(arrays) > 1 else (arrays[0], "YXS"))
            return levels
        return [(level.asarray(), series.axes) for level in series.levels]


def main(fixtures: Path = FIXTURES) -> int:
    failures = 0
    with tempfile.TemporaryDirectory() as tmp:
        for tiff in sorted([*fixtures.glob("*.tif"), *fixtures.glob("*.ndpi")]):
            out = Path(tmp) / (tiff.stem + ".vzip")
            p = subprocess.run([*CLI, str(tiff), str(out), tiff.resolve().as_uri()],
                               capture_output=True, text=True, check=False)
            if p.returncode == 0:
                source = source_problems(out, tiff, policy=FILE_SOURCES)  # the archive references the whole file
                failures += bool(source)
                if source:
                    print(f"{tiff.name:42s} SOURCE: {source[:5]}")
            if tiff.name.startswith("edge_") and not tiff.name.startswith("edge_reject"):
                continue  # compared between implementations by conformance/zarrify/compare.py
            if tiff.name.startswith(("unsupported", "edge_reject")):
                ok = p.returncode == 1 and not out.exists()
                failures += not ok
                print(f"{tiff.name:42s} {'refused: ' + p.stderr.strip() if ok else 'NOT REFUSED'}")
                continue
            if p.returncode:
                print(f"{tiff.name:42s} FAILED: {p.stderr.strip()[-300:]}")
                failures += 1
                continue
            summary = json.loads(p.stdout)
            group = zarr.open_group(refkv.zarr.open(str(out), policy=FILE_SOURCES), mode="r", zarr_format=3)
            ms = mapping(at(group.attrs, "ome", "multiscales", 0))
            names = [string(at(a, "name")) for a in sequence(ms["axes"])]
            datasets = sequence(ms["datasets"])
            problems = []
            want = expected_levels(tiff, group)
            if len(want) != len(datasets):
                problems.append(f"{len(datasets)} levels, tifffile has {len(want)}")
            for (level, axes), d in zip(want, datasets, strict=False):
                got = ndarray(group.get_array(string(at(d, "path")))[...])
                # tifffile's axes, renamed and reordered to ours.
                letters = [AXIS[a] for a in axes]
                data = np.transpose(level, [letters.index(n) for n in names])
                if got.dtype != data.dtype or not np.array_equal(got, data):
                    problems.append(f"level {at(d, 'path')} differs ({got.dtype} {got.shape} vs "
                                    f"{data.dtype} {data.shape})")
            failures += bool(problems)
            print(f"{tiff.name:42s} {problems or 'ok'} "
                  f"axes={''.join(names)} levels={summary['levels']} codec={summary.get('codec', '-')}")
    print(f"\n{failures} failures")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(*map(Path, sys.argv[1:2])))
