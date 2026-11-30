"""The fixtures whose layout or verdict their profile changed after the freeze (revised/README.md)."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import paths

# each format's list, where it has one
LISTS = [f for f in (paths.of(p).revised for p in paths.names()) if f.is_file()]


def names_of(path: Path) -> list[str]:
    """The fixture names of one format's list: its lines, less the comments."""
    return [line for line in path.read_text(encoding="utf-8").splitlines() if line and not line.startswith("#")]


REVISED = {name for path in LISTS for name in names_of(path)}
