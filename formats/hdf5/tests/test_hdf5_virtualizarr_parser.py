"""refkv's drop-in for VirtualiZarr's HDFParser (`refkv.formats.hdf5.virtualizarr_parser`), as
`refkv.experimental_virtualizarr.HDFParser`. conformance/virtualizarr compares it with
VirtualiZarr's own on more files."""

from typing import Any

import h5py
import numpy as np
import pytest
import virtualizarr.parsers
import zarr
from obspec_utils.registry import ObjectStoreRegistry
from obstore.store import LocalStore
from virtualizarr import open_virtual_dataset

from refkv.experimental_virtualizarr import HDFParser
from refkv.formats.hdf5.virtualizarr import _external


@pytest.fixture
def registry():
    return ObjectStoreRegistry({"file://": LocalStore(prefix="/")})


def tree(group):
    """A ManifestGroup's arrays and groups, by name, at every level."""
    return sorted(group.arrays), {k: tree(v) for k, v in group.groups.items()}


def test_hdf_parser(tmp_path, registry):
    """The drop-in presents a file's arrays and groups as VirtualiZarr's HDFParser does, given the
    same options: `group` with or without its leading `/`, and `drop_variables`, which names datasets
    and groups of that group alone; `reader_factory` is taken and changes nothing."""
    path = tmp_path / "twice.h5"
    with h5py.File(path, "w") as f:
        f.create_dataset("p", data=np.arange(4.0), chunks=(2,))
        f.create_dataset("q", data=np.arange(3.0))
        f.create_group("g").create_dataset("p", data=np.arange(2.0))
        f.create_group("h").create_dataset("r", data=np.arange(5.0))
    url = path.as_uri()
    combinations: list[dict[str, Any]] = [{}, {"drop_variables": ["p", "h"]}, {"group": "g"}, {"group": "/g"},
                                          {"group": "/"}, {"group": "."}, {"group": "./g/"},
                                          {"group": "g", "drop_variables": ["p"]},
                                          {"reader_factory": None}]
    for options in combinations:
        ours = HDFParser(**options)(url, registry)
        theirs = virtualizarr.parsers.HDFParser(**{k: v for k, v in options.items() if k != "reader_factory"})(
            url, registry)
        assert tree(ours._group) == tree(theirs._group), options
    p = zarr.open_array(HDFParser()(url, registry), path="p", mode="r", zarr_format=3)
    np.testing.assert_array_equal(p[...], np.arange(4.0))
    with open_virtual_dataset(url, registry=registry, parser=HDFParser(drop_variables=["p"])) as vds:
        assert set(vds.variables) == {"q"}


def linked(directory):
    """An HDF5 file of each kind of link and object reference, beside nothing its external link names.
    The second hard link is to a dataset nothing references: HDFParser names a reference's target by
    whichever of its paths HDF5 reports, which can be the link's."""
    path = directory / "linked.h5"
    with h5py.File(path, "w") as f:
        a = f.create_dataset("a", data=np.arange(3.0))
        g = f.create_group("g")
        g["hard"] = f.create_dataset("b", data=np.arange(2, dtype="i2"))
        g["soft"] = h5py.SoftLink("/a")
        g["relative"] = h5py.SoftLink("../a")
        f["dangling"] = h5py.SoftLink("/nowhere")
        f["ext"] = h5py.ExternalLink("other.h5", "x")
        null = h5py.Reference()
        g.create_dataset("refs", data=np.array([[a.ref, g.ref], [null, a.ref]], dtype=h5py.ref_dtype), chunks=(2, 2))
        record = np.dtype([("i", "<i4"), ("r", h5py.ref_dtype), ("s", h5py.string_dtype())])
        g.create_dataset("t", data=np.array([(1, a.ref, "x"), (2, g.ref, "yy"), (3, null, "")], dtype=record))
        f.attrs["one"] = a.ref
        g.attrs["refs"] = np.array([a.ref, null], dtype=h5py.ref_dtype)
        g.attrs["single"] = np.array([g.ref], dtype=h5py.ref_dtype)
        g.attrs["note"] = "text"
    return path


def nodes(store, group, at=""):
    """Each node's attributes, and each array's data type and values, by its path."""
    out: dict[str, Any] = {at: dict(group.metadata.attributes)}
    for name, array in group.arrays.items():
        values = np.asarray(zarr.open_array(store, path=f"{at}{name}", mode="r", zarr_format=3)[...])
        out[f"{at}{name}"] = (dict(array.metadata.attributes), array.metadata.data_type.to_json(zarr_format=3),
                              values.tolist())
    for name, child in group.groups.items():
        out |= nodes(store, child, f"{at}{name}/")
    return out


def test_hdf_parser_links_and_references(tmp_path, registry, monkeypatch):
    """With `links_and_references`, the drop-in presents links and object references as VirtualiZarr's
    HDFParser does: soft links (absolute, relative, to nothing), a second hard link and an external link
    recorded in their group's attributes; datasets of references and a compound's reference member as
    paths relative to their array; attributes of references, one, an array, an array of one, and a null
    one, as ref objects; any true value as true. (Dimension names, a compound's fill value and the chunk
    grid of references differ, as the HDF5 writer's docstring says.)"""
    url = linked(tmp_path).as_uri()
    theirs = virtualizarr.parsers.HDFParser(links_and_references=True)(url, registry)
    expected = nodes(theirs, theirs._group)
    for value in (True, 1):
        ours = HDFParser(links_and_references=value)(url, registry)
        assert tree(ours._group) == tree(theirs._group), value
        assert nodes(ours, ours._group) == expected, value
    # an external link's file is named by its file: URL, percent-encoded, which VirtualiZarr does not read
    directory = tmp_path / "my dir"
    directory.mkdir()
    url = linked(directory).as_uri()
    monkeypatch.chdir(tmp_path)
    for given in (url, url.replace("%20", " "), "my dir/linked.h5"):
        links = HDFParser(links_and_references=True)(given, registry)._group.metadata.attributes["links_references"]
        assert links["links"]["ext"] == {"ref": {"uri": (directory / "other.h5").as_uri(), "node": "/x"}}, given


def test_external_link_file():
    """An external link's file, as the HDF5 writer names it (`_external`): a name relative to the
    input's directory, or absolute, percent-encoded and resolved as RFC 3986 resolves a reference, at
    the root of a bucket too; a URL as it is."""
    for base, name, uri in [("s3://bkt/d/a.h5", "o b.h5", "s3://bkt/d/o%20b.h5"),
                            ("s3://bkt/a.h5", "o.h5", "s3://bkt/o.h5"),
                            ("s3://bkt/a.h5", "../up.h5", "s3://bkt/up.h5"),
                            ("https://host.example/a.h5", "sub/./x.h5", "https://host.example/sub/x.h5"),
                            ("s3://bkt/d/a.h5", "/x/../y z.h5", "file:///y%20z.h5"),
                            ("/data/my%20dir/a.h5", "a:é%.h5", "file:///data/my%20dir/a%3A%C3%A9%25.h5"),
                            ("/data/a.h5", "../../o.h5", "file:///o.h5"),
                            ("/data/a.h5", "//srv/o.h5", "file:///srv/o.h5"),
                            ("/data/a.h5", "/.//srv/o.h5", "file:///srv/o.h5"),
                            ("/data/a.h5", "/x://y.h5", "file:///x%3A/y.h5"),
                            ("/data/a.h5", "s3://b/k.h5", "s3://b/k.h5")]:
        assert _external(base, name) == uri, (base, name)


def dimensioned(directory):
    """An HDF5 file of each way HDFParser names an axis: by a dimension scale in the dataset's
    group, above it, beside it in a group whose name starts with the dataset's group's name, or
    below another group, or of a second hard link; by the dataset's own path, a dimension scale's
    (as h5py tells one by its `CLASS`: empty too, not padded with NULs nor of another length), but
    for an axis with one scale of its own, one with two of its own too; `phony_dim_<axis>`, of a
    dataset with no scale and of an axis with none beside one with one, and of a fixed-length string
    dataset; and of each, presented again by a soft link in
    another group, a dimension scale by the link's name, or by a hard link."""
    path = directory / "dimensioned.h5"
    with h5py.File(path, "w") as f:
        x = f.create_dataset("x", data=np.arange(3.0))
        x.make_scale("x")
        g = f.create_group("g")
        y = g.create_dataset("y", data=np.arange(2.0))
        y.make_scale("y")
        z = f.create_group("gg").create_dataset("z", data=np.arange(5.0))
        z.make_scale("z")
        v = g.create_dataset("v", data=np.zeros((3, 2, 5)))
        v.dims[0].attach_scale(x)
        v.dims[1].attach_scale(y)
        v.dims[2].attach_scale(z)
        w = f.create_dataset("w", data=np.zeros((2, 4)))
        w.dims[0].attach_scale(y)
        g.create_dataset("plain", data=np.zeros((4, 3)))
        f.create_dataset("text", data=np.array([b"ab", b"c"], dtype="S2"))
        h = f.create_group("h")
        for name in ("v", "w", "plain"):
            h[f"{name}_linked"] = h5py.SoftLink(f"/{'g/' if name != 'w' else ''}{name}")
        h["scale"] = h5py.SoftLink("/g/y")
        f["a_x"] = x  # a second hard link, before /x in byte order, by which HDF5 names the scale
        h["v_hard"] = v
        x2 = f.create_dataset("x2", data=np.arange(3.0))
        x2.make_scale("x2")
        s = f.create_dataset("s", data=np.zeros((3, 3, 3)))  # its scales attached before it is a scale
        s.dims[0].attach_scale(x)
        s.dims[1].attach_scale(x)
        s.dims[1].attach_scale(x2)
        for d, raw, padding, size in ((f.create_dataset("empty", data=np.arange(3.0)), b"", h5py.h5t.STR_NULLTERM, 16),
                                      (f.create_dataset("padded", data=np.arange(3.0)), b"DIMENSION_SCALE",
                                       h5py.h5t.STR_NULLPAD, 16),
                                      (f.create_dataset("long", data=np.arange(3.0)), b"DIMENSION_SCALE",
                                       h5py.h5t.STR_NULLTERM, 32),
                                      (s, b"DIMENSION_SCALE", h5py.h5t.STR_NULLTERM, 16)):
            kind = h5py.h5t.C_S1.copy()
            kind.set_size(size)
            kind.set_strpad(padding)
            h5py.h5a.create(d.id, b"CLASS", kind, h5py.h5s.create(h5py.h5s.SCALAR)).write(
                np.array(raw, dtype=f"S{size}"), mtype=kind)
    return path


def dimension_names(group, at=""):
    """Each array's dimension names, by its path."""
    out = {f"{at}{name}": array.metadata.dimension_names for name, array in group.arrays.items()}
    for name, child in group.groups.items():
        out |= dimension_names(child, f"{at}{name}/")
    return out


def test_hdf_parser_dimension_names(tmp_path, registry):
    """The drop-in names each array's axes as VirtualiZarr's HDFParser does, at the file's root and
    of a group, with and without `links_and_references`."""
    url = dimensioned(tmp_path).as_uri()
    combinations: list[dict[str, Any]] = [{}, {"group": "g"}, {"links_and_references": True}]
    for options in combinations:
        theirs = virtualizarr.parsers.HDFParser(**options)(url, registry)
        ours = HDFParser(**options)(url, registry)
        assert dimension_names(ours._group) == dimension_names(theirs._group), options


def test_hdf_parser_dimension_names_of_an_axis_of_two_scales(tmp_path, registry):
    """An axis with two dimension scales, on which HDFParser fails, is named by its first scale's
    link name, as the HDF5 convention names it."""
    path = tmp_path / "two.h5"
    with h5py.File(path, "w") as f:
        a, b = (f.create_dataset(name, data=np.arange(3.0)) for name in ("a", "b"))
        for scale in (a, b):
            scale.make_scale(scale.name[1:])
        t = f.create_dataset("t", data=np.zeros((3, 2)))
        t.dims[0].attach_scale(a)
        t.dims[0].attach_scale(b)
    with pytest.raises(ValueError, match="2 dimension scales"):
        virtualizarr.parsers.HDFParser()(path.as_uri(), registry)
    assert HDFParser()(path.as_uri(), registry)._group.arrays["t"].metadata.dimension_names == ("a", "phony_dim_1")
