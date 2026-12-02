"""tools/examples.py: what an example that does not run is put down to."""

import urllib.error

import examples
import paths
import pytest

TRACEBACK = """Traceback (most recent call last):
  File "https://not.the.error/x", line 1
a
b
c
d
refkv.errors.ResolutionError: https://a.test/d/x.svs: HTTP 503
"""


def down(url: str) -> None:
    raise urllib.error.HTTPError(url, 503, "down", None, None)  # type: ignore[arg-type]


def gone(url: str) -> None:
    raise urllib.error.HTTPError(url, 404, "gone", None, None)  # type: ignore[arg-type]


def answers(url: str) -> None:
    assert url


def test_outage():
    """An outage, by an error's end and the server's own answer; a server that answers, a file that is gone
    and an error that names no URL are none."""
    assert examples.outage(TRACEBACK, down) == "https://a.test/d/x.svs: HTTPError: HTTP Error 503: down"
    assert examples.outage(TRACEBACK, answers) is None
    assert examples.outage(TRACEBACK, gone) is None
    assert examples.outage("AttributeError: 'ReferenceStore' object has no attribute 'save_vzip'", down) is None


def test_verdict():
    """An example that runs, at once or the second time; one whose server has an outage; one that fails."""
    cases = [
        ([None], None, ("ok", "")),
        (["x", None], None, ("ok", "")),
        (["x"], "https://a.test/: down", ("unavailable", "https://a.test/: down")),
        (["x", "y\nAttributeError: z"], None, ("failed", "AttributeError: z")),
    ]
    for errors, why, want in cases:
        left = iter(errors)
        assert examples.verdict(lambda left=left: next(left), lambda _e, why=why: why) == want
        assert list(left) == []


def test_refkv():
    """This checkout's, with the header's extras, for every example."""
    here = f"@ {paths.PYTHON.as_uri()}"
    header = '# dependencies = ["refkv[zarr,images]>=0.2.0", "matplotlib"]\n'
    assert examples.refkv(header) == f"refkv[zarr,images] {here}"
    assert examples.refkv('# dependencies = ["refkv"]\n') == f"refkv {here}"
    for docs in paths.each("docs").values():
        if (docs / "example.py").is_file():
            assert here in examples.refkv((docs / "example.py").read_text(encoding="utf-8"))


def test_a_script_without_refkv():
    with pytest.raises(ValueError, match="does not name refkv"):
        examples.refkv("# dependencies = []\n")
