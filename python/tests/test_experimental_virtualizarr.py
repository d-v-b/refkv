"""refkv.experimental_virtualizarr: reference stores as VirtualiZarr manifest stores, RefkvParser,
and the formats' drop-in parsers.

conformance/virtualizarr compares refkv's parsers with VirtualiZarr's own."""

import inspect
import json
from types import SimpleNamespace

import h5py
import numcodecs
import numpy as np
import paths
import pytest
import tifffile
import virtualizarr.parsers
import xarray as xr
import zarr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore
from virtualizarr import open_virtual_dataset
from virtualizarr.parsers import HDFParser

import refkv
import refkv.experimental_virtualizarr
import refkv.pipeline.parse
from refkv import Concat, Policy, Range, ReferenceStore, Source
from refkv.errors import BudgetExceeded, ResolutionError
from refkv.experimental_virtualizarr import DEFAULT_LAYOUT, RefkvParser, _drop_ins, _present, manifest_store
from refkv.layouts import Layout, LayoutRejected
from refkv.zarrify import Rejected, zarrify

GROUP = b'{"zarr_format": 3, "node_type": "group", "attributes": {"title": "kinds"}}'


def array_document(shape, chunks, separator="/", encoding="default"):
    """A zarr.json for an uncompressed little-endian int32 array, its fill value -1."""
    return json.dumps({
        "zarr_format": 3,
        "node_type": "array",
        "shape": shape,
        "data_type": "int32",
        "chunk_grid": {"name": "regular", "configuration": {"chunk_shape": chunks}},
        "chunk_key_encoding": {"name": encoding, "configuration": {"separator": separator}},
        "fill_value": -1,
        "codecs": [{"name": "bytes", "configuration": {"endian": "little"}}],
        "attributes": {"units": "m"},
    }).encode()


def int32s(*values):
    return np.array(values, dtype="<i4").tobytes()


def read(store, path):
    """The values of the array at `path` in the ManifestStore `store`."""
    return np.asarray(zarr.open_array(store, path=path, mode="r", zarr_format=3)[...])


@pytest.fixture
def registry():
    return ObjectStoreRegistry({"file://": LocalStore()})


@pytest.fixture
def source(tmp_path):
    """A file holding the int32s 0..7, with a space in its name."""
    path = tmp_path / "the source.bin"
    path.write_bytes(int32s(*range(8)))
    return path


def v2_array():
    """The documents and chunks of a Zarr v2 array, big-endian, in F order, with a
    numcodecs filter and Blosc, no fill value and xarray's dimension names, under `v2/`; and its values."""
    values = np.arange(12, dtype=">i2").reshape(3, 4)
    memory: dict = {}
    array = zarr.create_array(
        memory, name="v2", shape=values.shape, chunks=(2, 2), dtype=values.dtype, zarr_format=2, order="F",
        filters=[numcodecs.Delta(dtype=">i2")],  # pyrefly: ignore[bad-argument-type]
        compressors=numcodecs.Blosc(shuffle=numcodecs.Blosc.BITSHUFFLE), fill_value=None,
        attributes={"_ARRAY_DIMENSIONS": ["y", "x"], "units": "s"})
    array[:2] = values[:2]  # the last row of chunks is left out: the fill value, the data type's default
    return {k: v.to_bytes() for k, v in memory.items() if k.startswith("v2/")}, np.where(
        np.arange(3)[:, None] < 2, values, 0)


def kinds_store(tmp_path, source):
    """A store with each kind of value a chunk can hold, and each chunk key encoding."""
    return ReferenceStore(
        {
            "zarr.json": GROUP,
            "kinds/zarr.json": array_document([18], [2]),
            # a range of a url source, and the same in a Concat of one
            "kinds/c/0": Range(source=0, offset=0, length=8),
            "kinds/c/1": Concat((Range(source=0, offset=8, length=8),)),
            # bytes, a literal range, and a range of a data source and of a key source
            "kinds/c/2": int32s(10, 11),
            "kinds/c/3": Range(data=int32s(12, 13)),
            "kinds/c/4": Range(source=1, offset=0, length=8),
            "kinds/c/5": Range(source=3, offset=0, length=8),
            # several ranges, one of a url source: read now and inlined
            "kinds/c/6": Concat((Range(data=int32s(20)), Range(source=0, offset=4, length=4))),
            # a range of a file whose name has a '#', which a manifest path cannot name: inlined
            "kinds/c/7": Range(source=4, offset=0, length=8),
            # kinds/c/8 is missing
            "dots/zarr.json": array_document([2, 2], [1, 1], separator="."),
            "dots/c.0.0": int32s(1),
            "dots/c.1.1": int32s(2),
            "v2_keys/zarr.json": array_document([2], [1], separator=".", encoding="v2"),
            "v2_keys/1": int32s(3),
            "scalar/zarr.json": array_document([], []),
            "scalar/c": int32s(4),
            "nested/zarr.json": GROUP,
            "nested/inner/zarr.json": array_document([2], [2]),
            # a source relative to the store's URL
            "nested/inner/c/0": Range(source=2, offset=24, length=8),
            "skipped/zarr.json": array_document([2], [2]),
            "skipped/c/0": int32s(16, 17),
        },
        [
            Source(url=source.as_uri()),
            Source(data=int32s(14, 15)),
            Source(url="the%20source.bin"),
            Source(key="skipped/c/0"),
            Source(url="a%23b.bin"),
        ],
        url=f"{tmp_path.as_uri()}/",
        policy=Policy(schemes=frozenset({"file"})),
    )


def test_manifest_store(tmp_path, source, registry):
    """Every kind of chunk, from a store in memory and the same store saved, with and without
    group= and skip_variables=, reads back the store's values through the ManifestStore."""
    (tmp_path / "a#b.bin").write_bytes(int32s(30, 31))
    in_memory = kinds_store(tmp_path, source)
    in_memory.save_vzip(tmp_path / "kinds.vzip")
    saved = refkv.open(str(tmp_path / "kinds.vzip"), policy=Policy(schemes=frozenset({"file"})))
    url = source.as_uri().replace("%20", " ")

    for store in (in_memory, saved):
        result = manifest_store(store, registry, skip_variables=["skipped"])
        assert dict(zarr.open_group(result, mode="r", zarr_format=3).attrs) == {"title": "kinds"}
        assert dict(zarr.open_array(result, path="kinds", mode="r", zarr_format=3).attrs) == {"units": "m"}
        np.testing.assert_array_equal(
            read(result, "kinds"), [0, 1, 2, 3, 10, 11, 12, 13, 14, 15, 16, 17, 20, 1, 30, 31, -1, -1])
        np.testing.assert_array_equal(read(result, "dots"), [[1, -1], [-1, 2]])
        np.testing.assert_array_equal(read(result, "v2_keys"), [-1, 3])
        assert read(result, "scalar") == 4
        np.testing.assert_array_equal(read(result, "nested/inner"), [6, 7])
        assert "skipped" not in result._group.arrays

        # single ranges of url sources stay references, by unquoted absolute URL; the rest is inlined
        refs = dict(result._group.arrays["kinds"].manifest.iter_refs())
        inlined = {"path": "__inlined__", "offset": 0, "length": 8}
        assert refs == {(0,): {"path": url, "offset": 0, "length": 8},
                        (1,): {"path": url, "offset": 8, "length": 8},
                        **dict.fromkeys([(2,), (3,), (4,), (5,), (6,), (7,)], inlined)}
        inner = dict(result._group.groups["nested"].arrays["inner"].manifest.iter_refs())
        assert inner == {(0,): {"path": url, "offset": 24, "length": 8}}

        nested = manifest_store(store, registry, group="nested")
        np.testing.assert_array_equal(read(nested, "inner"), [6, 7])

        everything = manifest_store(store, registry)
        np.testing.assert_array_equal(read(everything, "skipped"), [16, 17])

    # a Zarr v2 hierarchy, as Zarr v3: the array's values, and _ARRAY_DIMENSIONS its dimension names
    documents, values = v2_array()
    v2_store = ReferenceStore({".zgroup": b'{"zarr_format": 2}', **documents}, [])
    v2 = manifest_store(v2_store, registry)
    np.testing.assert_array_equal(read(v2, "v2"), values, strict=True)
    metadata = v2._group.arrays["v2"].metadata
    assert (metadata.dimension_names, metadata.attributes) == (("y", "x"), {"units": "s"})


def test_from_virtualizarr_roundtrip(tmp_path, registry):
    """A virtual dataset through a ReferenceStore and back keeps its references and values."""
    path = tmp_path / "source.h5"
    expected = xr.Dataset({"a": (("x", "y"), np.arange(12.0).reshape(3, 4))}, coords={"x": [1, 2, 3]},
                          attrs={"title": "roundtrip"})
    expected.to_netcdf(path, engine="h5netcdf", encoding={"a": {"chunksizes": (1, 4)}})
    with open_virtual_dataset(path.as_uri(), registry=registry, parser=HDFParser(),
                              loadable_variables=["x"]) as vds:
        store = ReferenceStore.from_virtualizarr(vds, registry=registry, policy=Policy(schemes=frozenset({"file"})))
        original = vds["a"].data.manifest.dict()

    result = manifest_store(store, registry)
    assert result._group.arrays["a"].manifest.dict() == original
    actual = xr.open_zarr(result, zarr_format=3, consolidated=False).load()
    xr.testing.assert_identical(actual, expected)


def test_refkv_parser(tmp_path, registry):
    """RefkvParser zarrifies a file, by path or file: URL, to its arrays without refkv's `refkv_source`,
    with each of its options."""
    path = tmp_path / "a file.h5"
    data = np.arange(16.0).reshape(4, 4)
    with h5py.File(path, "w") as f:
        f.create_dataset("a", data=data, chunks=(2, 2), compression="gzip")
        f.create_dataset("g/b", data=data)

    for url in (str(path), path.as_uri()):
        result = RefkvParser()(url, registry)
        # the refkv.experimental-virtualizarr layout: no refkv_source, and none of refkv's declarations
        assert "refkv_source" not in result._group.groups
        assert "refkv_zarrified" not in result._group.metadata.attributes
        np.testing.assert_array_equal(read(result, "a"), data)
        np.testing.assert_array_equal(read(result, "g/b"), data)
        assert result._group.arrays["a"].manifest.shape_chunk_grid == (2, 2)

    assert set(RefkvParser(skip_variables=["a"])(str(path), registry)._group.arrays) == set()
    assert set(RefkvParser(group="g")(str(path), registry)._group.arrays) == {"b"}
    bare = RefkvParser(layout=Layout("refkv.example.bare"))(str(path), registry)
    np.testing.assert_array_equal(read(bare, "a"), data)
    policy = Policy(prefixes=(f"{tmp_path.as_uri()}/",))
    with_policy = RefkvParser(policy=policy)(str(path), registry)
    np.testing.assert_array_equal(read(with_policy, "a"), data)

    with open_virtual_dataset(path.as_uri(), registry=registry, parser=RefkvParser()) as vds:
        assert set(vds.variables) == {"a"}

    # an ENVI raster by its data file, as VirtualiZarr names it: zarrified from the header beside
    # it, and presented by the refkv.experimental-virtualizarr layout under the data file's name
    raster = np.arange(12, dtype="<i2").reshape(1, 3, 4)
    (tmp_path / "e.img").write_bytes(raster.tobytes())
    (tmp_path / "e.hdr").write_text(ENVI_HEADER)
    envi = RefkvParser()((tmp_path / "e.img").as_uri(), registry)
    [name] = envi._group.arrays
    np.testing.assert_array_equal(read(envi, name), raster, strict=True)
    # the data file named, not another the header's name also gives
    (tmp_path / "e.dat").write_bytes((raster + 100).tobytes())
    dat = RefkvParser()((tmp_path / "e.dat").as_uri(), registry)
    np.testing.assert_array_equal(read(dat, name), raster + 100, strict=True)
    assert {e["path"] for e in dat._group.arrays[name].manifest.dict().values()} == {
        (tmp_path / "e.dat").as_uri()}


ENVI_HEADER = ("ENVI\nsamples = 4\nlines = 3\nbands = 1\nheader offset = 0\nfile type = ENVI Standard\n"
               "data type = 2\ninterleave = bsq\nbyte order = 0\n")


def test_refkv_parser_raises_a_limit_passed_and_reads_with_it_raised(tmp_path, registry):
    """An input past a limit of refkv's budget raises BudgetExceeded naming it, through the parser's
    layout and refkv's own alike, and not an input read some other way (an ENVI header beside it,
    whose one chunk is within the limit); raised, it is read."""
    path = tmp_path / "a.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("a", data=np.arange(256.0).reshape(16, 16), chunks=(1, 1))
    (tmp_path / "a.hdr").write_text(ENVI_HEADER)
    for layout in (DEFAULT_LAYOUT, None):
        with pytest.raises(BudgetExceeded) as e:
            RefkvParser(layout=layout, limits={"rows": 64})(path.as_uri(), registry)
        assert e.value.limit == "rows"
        assert set(RefkvParser(layout=layout, limits={"rows": 2**62})(path.as_uri(), registry)._group.arrays) == {"a"}


def test_refkv_parser_reads_an_input_once(tmp_path, registry, monkeypatch):
    """With a layout, the parser parses an input once, whether the layout reads its profile
    (HDF5) or not (TIFF, written as refkv's own output of the same parse), and gives the
    arrays refkv's own output has for the one its layout does not read."""
    data = np.arange(16, dtype="<u2").reshape(4, 4)
    with h5py.File(tmp_path / "a.h5", "w") as f:
        f.create_dataset("a", data=data)
    tifffile.imwrite(tmp_path / "a.tif", data, photometric="minisblack")
    parses: list[str] = []
    parse = refkv.pipeline.parse.parse_async

    async def counted(location, *args, **kwargs):
        parses.append(str(location))
        return await parse(location, *args, **kwargs)

    monkeypatch.setattr(refkv.pipeline.parse, "parse_async", counted)
    for name in ("a.h5", "a.tif"):
        parses.clear()
        result = RefkvParser()((tmp_path / name).as_uri(), registry)
        assert len(parses) == 1, name
        [array] = result._group.arrays
        np.testing.assert_array_equal(read(result, array).reshape(4, 4), data)
    own = RefkvParser(layout=None)((tmp_path / "a.tif").as_uri(), registry)
    assert set(result._group.arrays) == set(own._group.arrays)


def test_refkv_parser_gives_refkv_s_own_output_of_an_input_its_layout_refuses(tmp_path, registry, monkeypatch):
    """An input whose profile the parser's layout reads, and which the layout refuses (a FITS
    image with BSCALE = 0, which refkv's own output records and does not apply), is written as
    refkv's own output of the same parse."""
    cards = ["SIMPLE  =                    T", "BITPIX  =                   16", "NAXIS   =                    1",
             "NAXIS1  =                    2", "BSCALE  =                  0.0", "END"]
    header = "".join(c.ljust(80) for c in cards).ljust(2880).encode()
    path = tmp_path / "zero.fits"
    path.write_bytes(header + np.array([1, 2], ">i2").tobytes().ljust(2880, b"\0"))
    with pytest.raises(LayoutRejected, match="BSCALE = 0"):
        zarrify(str(path), layout=Layout("refkv.experimental-virtualizarr"))
    parses: list[str] = []
    parse = refkv.pipeline.parse.parse_async

    async def counted(location, *args, **kwargs):
        parses.append(str(location))
        return await parse(location, *args, **kwargs)

    monkeypatch.setattr(refkv.pipeline.parse, "parse_async", counted)
    result = RefkvParser()(path.as_uri(), registry)
    assert len(parses) == 1
    own = RefkvParser(layout=None)(path.as_uri(), registry)
    assert set(result._group.arrays) == set(own._group.arrays) != set()
    for name in own._group.arrays:
        np.testing.assert_array_equal(read(result, name), read(own, name), strict=True)


def test_refkv_parser_gives_refkv_s_own_output_of_a_store_of_dicom_files(registry):
    """A store of DICOM files keeps no IR, so no layout is given it: the parser, with its layout,
    writes what it writes without one."""
    series = min(p for p in paths.of("dicom_series").fixtures.iterdir() if p.is_dir())
    result = RefkvParser()(f"{series.as_uri()}/", registry)
    own = RefkvParser(layout=None)(f"{series.as_uri()}/", registry)
    assert set(result._group.groups) == set(own._group.groups) != set()


def parameters(of):
    """The parameters of the callable `of`, without their annotations: each one's name, kind and default."""
    return [(p.name, p.kind, p.default) for p in inspect.signature(of).parameters.values()]


@pytest.mark.parametrize("name", sorted(_drop_ins()))
def test_a_drop_in_has_the_signature_of_virtualizarr_s_parser(name):
    """Each format's drop-in parser takes what VirtualiZarr's parser of its name takes, in the same
    order and with the same defaults, and is called as it is."""
    ours, theirs = getattr(refkv.experimental_virtualizarr, name), getattr(virtualizarr.parsers, name)
    assert parameters(ours) == parameters(theirs)
    assert parameters(ours.__call__) == parameters(theirs.__call__)


def test_present(tmp_path, registry):
    """What a format's drop-in parser gives: the input as the refkv.experimental-virtualizarr layout
    presents it, without refkv_source, from the group named, less the arrays and groups `drop`
    names in that group and in no group below it."""
    path = tmp_path / "twice.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("p", data=np.arange(4.0))
        f.create_dataset("q", data=np.arange(3.0))
        f.create_group("g").create_dataset("p", data=np.arange(2.0))
        f.create_group("h").create_dataset("r", data=np.arange(5.0))

    def tree(group):
        return sorted(group.arrays), {k: tree(v) for k, v in group.groups.items()}

    url = path.as_uri()
    assert tree(_present(url, registry, "hdf5")._group) == (["p", "q"], {"g": (["p"], {}), "h": (["r"], {})})
    assert tree(_present(url, registry, "hdf5", drop=["p", "h"])._group) == (["q"], {"g": (["p"], {})})
    assert tree(_present(url, registry, "hdf5", group="g")._group) == (["p"], {})
    assert tree(_present(url, registry, "hdf5", group="g", drop=["p"])._group) == ([], {})
    np.testing.assert_array_equal(read(_present(url, registry, "hdf5"), "g/p"), np.arange(2.0))


def test_present_rejects_an_input_of_another_format(tmp_path, registry):
    path = tmp_path / "a.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("a", data=np.arange(4.0))
    with pytest.raises(Rejected, match="not a FITS file"):  # by the profile named's own rules
        _present(path.as_uri(), registry, "fits")


def test_present_rejects_a_store(registry):
    """A store given to a file format's drop-in is rejected, as no file of the format."""
    store = paths.fixture("zarr2/zarr2_hierarchy")
    for url in (f"{store.as_uri()}/", store.as_uri()):
        with pytest.raises(Rejected, match="a store, not a file of the hdf5 profile"):
            _present(url, registry, "hdf5")


@pytest.mark.parametrize("group", ["missing", "p"])
@pytest.mark.parametrize("entry", ["_present", "RefkvParser", "manifest_store"])
def test_a_group_the_input_does_not_have_raises(tmp_path, registry, group, entry):
    """A group the input does not have, or an array's path, raises a ValueError naming the group,
    from each way in: zarr's own error names refkv's internal store."""
    path = tmp_path / "a.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("p", data=np.arange(4.0))
    calls = {"_present": lambda: _present(path.as_uri(), registry, "hdf5", group=group),
             "RefkvParser": lambda: RefkvParser(group=group)(path.as_uri(), registry),
             "manifest_store": lambda: manifest_store(zarrify(str(path)), registry, group=group)}
    with pytest.raises(ValueError, match=f"'{group}' is not a group of the input"):
        calls[entry]()


def test_present_raises_the_layout_s_refusal(tmp_path, registry):
    """An input the layout refuses (a FITS image with BSCALE = 0) is refused, where RefkvParser would
    write it as refkv's own output."""
    cards = ["SIMPLE  =                    T", "BITPIX  =                   16", "NAXIS   =                    1",
             "NAXIS1  =                    2", "BSCALE  =                  0.0", "END"]
    path = tmp_path / "zero.fits"
    path.write_bytes("".join(c.ljust(80) for c in cards).ljust(2880).encode() + bytes(2880))
    with pytest.raises(LayoutRejected, match="BSCALE = 0"):
        _present(path.as_uri(), registry, "fits")


@pytest.fixture
def modules(monkeypatch):
    """Sets the formats' `virtualizarr_parser` modules discovery finds: call it with them."""

    def found(*named):
        modules = {str(i): SimpleNamespace(__name__=f"m{i}", __all__=list(n), **n) for i, n in enumerate(named)}
        monkeypatch.setattr(refkv.experimental_virtualizarr, "profile_modules", lambda _: modules)
        _drop_ins.cache_clear()

    yield found
    _drop_ins.cache_clear()


def test_two_formats_naming_one_drop_in_raises(modules):
    modules({"Parser": 1}, {"Parser": 2})
    with pytest.raises(ImportError, match=r"m1 names Parser, which refkv\.experimental_virtualizarr already has"):
        _drop_ins()


def test_a_drop_in_named_as_the_module_s_own_name_raises(modules):
    modules({"RefkvParser": 1})
    with pytest.raises(ImportError, match="m0 names RefkvParser"):
        _drop_ins()


def test_a_drop_in_its_module_does_not_define_raises(modules):
    modules({})
    refkv.experimental_virtualizarr.profile_modules("virtualizarr_parser")["0"].__all__.append("Missing")
    with pytest.raises(ImportError, match="m0's __all__ names Missing, which it does not define"):
        _drop_ins()


@pytest.mark.usefixtures("modules")  # which clears discovery's cache after the test
def test_a_star_import_whose_discovery_raises_attribute_error_raises(monkeypatch):
    """`import *` takes an AttributeError from `__all__` for no `__all__`, and would import every name."""

    def broken(_: str) -> None:
        raise AttributeError("a format's module is broken")

    monkeypatch.setattr(refkv.experimental_virtualizarr, "profile_modules", broken)
    with pytest.raises(ImportError, match="finding the drop-in parsers failed: a format's module is broken"):
        exec("from refkv.experimental_virtualizarr import *", {})  # noqa: S102 (no star import in a function)


def test_a_name_no_format_defines_raises():
    with pytest.raises(AttributeError, match="has no attribute 'NoSuchParser'"):
        refkv.experimental_virtualizarr.NoSuchParser  # noqa: B018 (the lookup is what is tested)


def test_unsupported_input_without_header_raises(tmp_path, registry):
    """An input no profile accepts, with no ENVI header beside it, is refused as zarrify
    refuses it."""
    path = tmp_path / "e.img"
    path.write_bytes(bytes(24))
    with pytest.raises(Rejected, match="not a file of any supported format"):
        RefkvParser()(path.as_uri(), registry)


def test_scheme_outside_policy_raises(registry):
    store = ReferenceStore(
        {"zarr.json": GROUP, "a/zarr.json": array_document([1], [1]), "a/c/0": Range(length=4)},
        [Source(url="s3://bucket/source.bin")],
    )
    with pytest.raises(ResolutionError, match="the scheme 's3' is not allowed"):
        manifest_store(store, registry)


def test_local_source_not_allowed_raises(source, registry):
    """A registered file:// store does not let a store name local files its policy refuses."""
    store = ReferenceStore(
        {"zarr.json": GROUP, "a/zarr.json": array_document([1], [1]), "a/c/0": Range(length=4)},
        [Source(url=source.as_uri())],
    )
    with pytest.raises(ResolutionError, match="reads a local file only when it is allowed"):
        manifest_store(store, registry)


def test_inlined_local_source_not_allowed_raises(source, registry):
    """A chunk read to be inlined is read under the store's policy too."""
    store = ReferenceStore(
        {"zarr.json": GROUP, "a/zarr.json": array_document([2], [2]),
         "a/c/0": Concat((Range(data=int32s(0)), Range(length=4)))},
        [Source(url=source.as_uri())],
    )
    with pytest.raises(ResolutionError, match="reads a local file only when it is allowed"):
        manifest_store(store, registry)


def test_malformed_local_source_raises(tmp_path, registry):
    """A file: source that breaks the rules of spec §5
    <https://github.com/d-v-b/refkv/blob/main/spec/refkv.md#5-source-table> is refused as the reader
    refuses it."""
    store = ReferenceStore(
        {"zarr.json": GROUP, "a/zarr.json": array_document([1], [1]), "a/c/0": Range(length=4)},
        [Source(url=f"{tmp_path.as_uri()}/a%2Fb.bin")],
        policy=Policy(prefixes=(f"{tmp_path.as_uri()}/",)),
    )
    with pytest.raises(ResolutionError, match=r"a%2Fb\.bin: "):
        manifest_store(store, registry)
