"""conformance/corpus.py: the fixture corpus's inputs, by the registry's rules, in a tree of fixtures
laid out here and in the repository's."""

import corpus
import paths


def test_the_inputs_are_the_registrys_files_and_stores(tmp_path):
    """A file of any fixture directory whose name ends in a profile's suffix (a suffix of several
    parts too), wherever it is below the directory, is an input; a store profile's directory's
    directories are stores, and the files in them are theirs, not inputs; a file of no suffix is no
    input. `top_level` is what lies directly in a directory, but hidden names; `rejected` is by the
    input's own name."""
    store = corpus.store_profiles()[0]
    suffix = max(corpus.suffixes(), key=lambda s: s.count("."))  # one of several parts, as `.nii.gz`
    files = {
        "a/one" + suffix: b"1",
        "a/deep/two" + suffix: b"2",
        "a/x_reject_three" + suffix: b"3",
        "a/notes.txt": b"",
        "a/.hidden" + suffix: b"",
        f"{store}/s/in_a_store{suffix}": b"4",
        f"{store}/s/zarr.json": b"{}",
        f"{store}/t_reject/zarr.json": b"{}",
        f"{store}/loose{suffix}": b"5",
    }
    for key, data in files.items():
        (tmp_path / key).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / key).write_bytes(data)
    tree = paths.FixtureTree.under(tmp_path)
    assert corpus.files(tree) == [f"a/.hidden{suffix}", f"a/deep/two{suffix}", f"a/one{suffix}",
                                  f"a/x_reject_three{suffix}", f"{store}/loose{suffix}"]
    assert corpus.stores(tree) == [f"{store}/s", f"{store}/t_reject"]
    assert corpus.inputs(tree) == [f"a/.hidden{suffix}", f"a/deep/two{suffix}", f"a/one{suffix}",
                                   f"a/x_reject_three{suffix}", f"{store}/loose{suffix}", f"{store}/s/",
                                   f"{store}/t_reject/"]
    assert corpus.top_level(tree) == ["a/deep/", "a/notes.txt", f"a/one{suffix}", f"a/x_reject_three{suffix}",
                                      f"{store}/loose{suffix}", f"{store}/s/", f"{store}/t_reject/"]
    assert [k for k in corpus.inputs(tree) if corpus.rejected(k)] == [f"a/x_reject_three{suffix}",
                                                                       f"{store}/t_reject/"]


def test_the_repositorys_corpus_names_fixtures_that_exist():
    """Every input of the repository's corpus is a fixture, a store a directory and a file a file,
    and every store profile with fixtures has stores among them."""
    inputs = corpus.inputs()
    assert inputs
    for key in inputs:
        path = paths.fixture(key.removesuffix("/"))
        assert path.is_dir() if key.endswith("/") else path.is_file(), key
    with_stores = {p for p in corpus.store_profiles() if paths.of(p).fixtures.is_dir()}
    assert with_stores == {k.partition("/")[0] for k in corpus.stores()}
