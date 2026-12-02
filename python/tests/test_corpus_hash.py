"""tools/corpus_hash.py: the corpus lines' fingerprints."""

import hashlib
import json
from pathlib import Path
from types import SimpleNamespace

import corpus_hash
import pytest
from proxy import BLOCK, Upstream


def test_parse():
    cases = [
        ("https://a.test/x.nd2|x", ("https://a.test/x.nd2", "x", [], None)),
        ("https://a.test/s/|s|py-only", ("https://a.test/s/", "s", ["py-only"], None)),
        ("https://a.test/x|x|ends-sha256=ab", ("https://a.test/x", "x", [], "ends-sha256=ab")),
        ("https://a.test/s/|s|py-only|listing-sha256=cd", ("https://a.test/s/", "s", ["py-only"], "listing-sha256=cd")),
    ]
    for line, want in cases:
        assert corpus_hash.parse(line) == want, line


def test_parse_rejects_two_fingerprints():
    with pytest.raises(ValueError, match="more than one fingerprint"):
        corpus_hash.parse("https://a.test/x|x|ends-sha256=ab|ends-sha256=cd")


def cached(cache: Path, url: str, suffix: str, data: bytes | str) -> None:
    f = cache / f"{hashlib.sha256(url.encode()).hexdigest()}{suffix}"
    f.write_bytes(data) if isinstance(data, bytes) else f.write_text(data)


def test_fingerprint(tmp_path):
    """From the cache alone: a file's size, first and last block; a store's listing."""
    upstream = Upstream(tmp_path)
    body = bytes(range(256)) * (BLOCK // 128 + 3)  # three blocks, the last partial
    blocks = [body[i : i + BLOCK] for i in range(0, len(body), BLOCK)]
    url = "https://a.test/x.tif"
    cached(tmp_path, url, ".size", str(len(body)))
    cached(tmp_path, url, ".0", blocks[0])
    cached(tmp_path, url, ".2", blocks[2])
    want = hashlib.sha256(f"{len(body)}\n".encode() + blocks[0] + blocks[2]).hexdigest()
    assert corpus_hash.fingerprint(upstream, url, cache_only=True) == f"ends-sha256={want}"
    small = "https://a.test/small.dcm"  # one block, hashed once
    cached(tmp_path, small, ".size", "3")
    cached(tmp_path, small, ".0", b"abc")
    want = hashlib.sha256(b"3\nabc").hexdigest()
    assert corpus_hash.fingerprint(upstream, small, cache_only=True) == f"ends-sha256={want}"
    store = "https://a.test/s.zarr/"
    (tmp_path / (hashlib.sha256(f"list:{store}|".encode()).hexdigest() + ".json")).write_text(
        json.dumps([[".zgroup", 24], ["a/0", 7]]))
    want = hashlib.sha256(b".zgroup\t24\na/0\t7\n").hexdigest()
    assert corpus_hash.fingerprint(upstream, store, cache_only=True) == f"listing-sha256={want}"


def test_fingerprint_of_an_uncached_input_is_not_read(tmp_path):
    upstream = Upstream(tmp_path)
    for url in ("https://a.test/x.tif", "https://a.test/s.zarr/"):
        with pytest.raises(corpus_hash.NotCachedError):
            corpus_hash.fingerprint(upstream, url, cache_only=True)
    cached(tmp_path, "https://a.test/x.tif", ".size", str(3 * BLOCK))
    cached(tmp_path, "https://a.test/x.tif", ".0", b"\0" * BLOCK)  # the last block is not cached
    with pytest.raises(corpus_hash.NotCachedError):
        corpus_hash.fingerprint(upstream, "https://a.test/x.tif", cache_only=True)


@pytest.fixture
def corpora(tmp_path, monkeypatch):
    """Two formats' corpora, each of one input without a fingerprint, which is `new`."""
    found = {}
    for p in ("a", "b"):
        found[p] = tmp_path / f"{p}.txt"
        found[p].write_text(f"https://a.test/{p}|{p}\n")
    monkeypatch.setattr(corpus_hash, "paths", SimpleNamespace(each=lambda kind: {"corpus": found}[kind]))
    monkeypatch.setattr(corpus_hash, "Upstream", lambda _cache: None)
    monkeypatch.setattr(corpus_hash, "fingerprint", lambda _upstream, url, _cache_only: f"ends-sha256={url[-1]}")
    return found


def test_record_one_format(corpora):
    """With `--format`, only that format's corpus is written; without, every one is."""
    plain = {p: f"https://a.test/{p}|{p}\n" for p in corpora}
    recorded = {p: f"https://a.test/{p}|{p}|ends-sha256={p}\n" for p in corpora}
    for argv, want in ((["record", "--format", "a"], {**plain, "a": recorded["a"]}), (["record"], recorded)):
        assert corpus_hash.main(argv) == 0
        assert {p: f.read_text() for p, f in corpora.items()} == want, argv


def test_check_one_format(corpora, capsys):
    """With `--format`, only that format's corpus is checked, and none is written."""
    assert corpus_hash.main(["record", "--format", "a"]) == 0
    before = {p: f.read_text() for p, f in corpora.items()}
    for argv, want in ((["check", "--format", "a"], 0), (["check", "--format", "b"], 1), (["check"], 1)):
        assert corpus_hash.main(argv) == want, argv
    assert "b b: no fingerprint -> ends-sha256=b" in capsys.readouterr().out
    assert {p: f.read_text() for p, f in corpora.items()} == before


def test_record_refuses_a_format_without_a_corpus(corpora):
    before = {p: f.read_text() for p, f in corpora.items()}
    with pytest.raises(SystemExit) as e:
        corpus_hash.main(["record", "--format", "c"])
    assert e.value.code == 2
    assert {p: f.read_text() for p, f in corpora.items()} == before
