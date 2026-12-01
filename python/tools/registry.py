"""The profile registry, staged for the sdist.

The registry is one file per format, formats/<p>/profile.json at the repository's root, which the
core's build.rs reads from beside the crates (../../formats from rust/refkv-core). The sdist holds
this directory's files and the crates (rust/...) at its root, so it must hold the registry at its
root too, as formats/<p>/profile.json. maturin's `include` takes only paths inside this directory,
so the registry is copied here, to python/formats/ (ignored by git), for the sdist build alone:

    registry.py stage           copy it (CI's release builds, whose checkout is thrown away)
    registry.py run -- CMD...   copy it, run CMD, and remove the copy

pyproject.toml's `[tool.maturin] include` names the copy."""

from __future__ import annotations

import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import paths

REGISTRY = paths.FORMATS
# the copy: python/ holds the registry where the root does
STAGED = paths.PYTHON / paths.rel(REGISTRY)
# each entry, from the registry's directory
ENTRY = Path(paths.template("profile", "*")).relative_to(paths.rel(REGISTRY)).as_posix()


def stage() -> int:
    """Copy each formats/<p>/profile.json into python/formats/<p>/; the number copied."""
    shutil.rmtree(STAGED, ignore_errors=True)
    entries = sorted(REGISTRY.glob(ENTRY))
    if not entries:
        raise SystemExit(f"no registry entry in {REGISTRY}")
    for entry in entries:
        target = STAGED / entry.relative_to(REGISTRY)
        target.parent.mkdir(parents=True)
        shutil.copyfile(entry, target)
    return len(entries)


def main(argv: list[str]) -> int:
    if argv == ["stage"]:
        print(f"staged {stage()} registry entries in {STAGED}")
        return 0
    if len(argv) >= 3 and argv[:2] == ["run", "--"]:
        stage()
        try:
            return subprocess.run(argv[2:], check=False).returncode
        finally:
            shutil.rmtree(STAGED, ignore_errors=True)
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
