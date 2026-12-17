"""The H5J profile (formats/h5j/spec.md <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md>)
against the readers of what an H5J file holds: each channel's array against ffmpeg's decoding of
its MP4 file (PyAV over the dataset's bytes, which h5py reads), cropped by `/Channels`'s padding as
the Fiji H5J loader crops it, voxel for voxel; the image's scale, unit and window, and every
attribute, against h5py; the channels the profile records rather than zarrifies; and the inputs
it rejects. The IR covers the file, which the output references whole (ir_helpers.zarrified)."""

import io
import json
import re
import shutil

import av
import h5py
import numpy as np
import paths
import pytest
from ir_helpers import zarrified as shared_zarrified

from refkv import _core
from refkv._narrow import at, integer, mapping, ndarray, sequence, string
from refkv.build import read
from refkv.errors import BudgetExceeded
from refkv.host import planner
from refkv.zarrify import zarrify

FILES = sorted(p for p in paths.of("h5j").fixtures.iterdir() if "reject" not in p.name)


def zarrified(path, tmp_path, chunk_frames=None):
    """(the output, the hierarchy's root group), at most `chunk_frames` pictures a chunk (None: the
    profile's 256)."""
    out, root, _ir = shared_zarrified(path, tmp_path, "h5j", chunking=_core.Chunking(chunk_frames=chunk_frames))
    return out, root


def attribute(v):
    """An HDF5 attribute's value as the HDF5 convention writes it: a fixed-length string its text,
    an array its list, a number itself."""
    if isinstance(v, bytes):
        return v.decode()
    if isinstance(v, np.ndarray):
        return v.tolist()
    return v.item() if isinstance(v, np.generic) else v


def attributes(obj) -> dict:
    return {k: attribute(v) for k, v in obj.attrs.items()}


def bit_depth(data: bytes) -> int:
    """The bits of a sample of an MP4 file's video track, as ffmpeg's decoder gives them."""
    c = av.open(io.BytesIO(data), mode="r")
    return max(x.bits for x in next(iter(c.decode(video=0))).format.components)


def decoded(data: bytes) -> np.ndarray:
    """ffmpeg's decoding of an MP4 file's video track: the luma plane of each picture, in the
    order the decoder outputs them, which is presentation order: [pictures, height, width]."""
    c = av.open(io.BytesIO(data), mode="r")
    frames = list(c.decode(video=0))
    wide = any(x.bits > 8 for x in frames[0].format.components)
    dtype = np.dtype("<u2") if wide else np.dtype(np.uint8)
    planes = [np.frombuffer(f.planes[0], dtype).reshape(f.height, -1)[:, :f.width] for f in frames]
    return np.stack(planes).astype(dtype.newbyteorder("="))


@pytest.mark.parametrize("chunk_frames", [None, 7])
@pytest.mark.parametrize("path", FILES, ids=lambda p: p.name)
def test_channels_are_ffmpegs_decoding(path, chunk_frames, tmp_path):
    """Every zarrified channel is ffmpeg's decoding of its MP4 file, less the padding, value for
    value, in chunks of the profile's size and of 7 pictures (several chunks, each with its
    lead-in); its image and source metadata are the file's, as h5py reads it."""
    out, root = zarrified(path, tmp_path, chunk_frames)
    meta = mapping(at(root.attrs, "refkv_zarrified", "h5j"))
    with h5py.File(path, "r") as f:
        group = f["Channels"]
        assert meta["attributes"] == attributes(f)
        assert meta["channels_attributes"] == attributes(group)
        pad_right = int(group.attrs.get("pad_right", [0])[0])
        pad_bottom = int(group.attrs.get("pad_bottom", [0])[0])
        voxel = [float(x) for x in f.attrs["voxel_size"]]
        listed = [mapping(c) for c in sequence(meta["channels"])]
        assert [c["name"] for c in listed] == sorted(group, key=lambda n: int(n.split("_")[1]))
        presented = [string(c["name"]) for c in listed if c["path"] is not None]
        assert presented == [at(c, "name") for c in sequence(out.summary["channels"])]
        assert presented
        for name in presented:
            d = group[name]
            data = d[()].tobytes()
            image = root.get_group(name)
            # the image: z, y, x in micrometer, the voxel size reversed, the window the samples'
            ome = mapping(image.attrs["ome"])
            (ms,) = sequence(ome["multiscales"])
            assert [(at(a, "name"), at(a, "unit")) for a in sequence(at(ms, "axes"))] == [
                ("z", "micrometer"), ("y", "micrometer"), ("x", "micrometer")]
            (ds,) = sequence(at(ms, "datasets"))
            assert at(ds, "path") == "0"
            assert at(ds, "coordinateTransformations") == [{"type": "scale", "scale": voxel[::-1]}]
            want = decoded(data)
            want = want[:, :want.shape[1] - pad_bottom, :want.shape[2] - pad_right]
            got = ndarray(image.get_array("0")[...])
            assert got.dtype == want.dtype
            assert got.shape == want.shape
            assert np.array_equal(got, want)
            bits = integer(at(image.attrs, "refkv_zarrified", "h5j", "track", "bit_depth"))
            assert bits == bit_depth(data)
            (channel,) = sequence(at(ome, "omero", "channels"))
            assert at(channel, "label") == d.attrs["content_type"].decode()
            assert at(channel, "window") == {"min": 0, "max": 2**bits - 1, "start": 0, "end": 2**bits - 1}
            # the channel's source metadata: its dataset, where its MP4 file is, its attributes
            own = mapping(at(image.attrs, "refkv_zarrified", "h5j"))
            assert own["dataset"] == f"Channels/{name}"
            assert (own["offset"], own["length"]) == (d.id.get_offset(), len(data))
            assert own["attributes"] == attributes(d)
            track = mapping(own["track"])
            height, width = integer(track["height"]) - pad_bottom, integer(track["width"]) - pad_right
            assert (integer(track["frames"]), height, width) == want.shape
            assert track["chroma"] == "4:0:0"
            # a chunk is whole coded pictures: the padding is past the array's end
            doc = json.loads(out.bytes_entries[f"{name}/0/zarr.json"])
            grid = doc["chunk_grid"]
            shapes = grid["configuration"]["chunk_shape" if grid["name"] == "regular" else "chunk_shapes"]
            assert shapes[1:] == [track["height"], track["width"]]
            assert doc["codecs"][0]["configuration"]["plane"] == "y"
            assert doc["dimension_names"] == ["z", "y", "x"]


def test_records_the_channels_it_does_not_zarrify(tmp_path):
    """A channel that is not an MP4 file of 4:0:0 pictures in a contiguous dataset of bytes is listed
    with the reason, and has no group (formats/h5j/spec.md §8.2
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>)."""
    out, root = zarrified(paths.of("h5j").fixtures / "h5j_recorded.h5j", tmp_path)
    listed = [mapping(c) for c in sequence(at(root.attrs, "refkv_zarrified", "h5j", "channels"))]
    assert listed == [
        {"name": "Channel_0", "path": "Channel_0", "reason": None},
        {"name": "Channel_1", "path": None,
         "reason": "its MP4 file: the 1852797984-byte an M box at 0 is outside its parent, which ends at 1024"},
        {"name": "Channel_2", "path": None, "reason": "a dataset of chunked storage, not contiguous"},
        {"name": "Channel_3", "path": None, "reason": "its pictures are 4:2:0, not 4:0:0 (monochrome)"},
        {"name": "Channel_4", "path": None, "reason": "a dataset of uint16 of shape [16], not bytes of one dimension"},
    ]
    assert sorted(root.group_keys()) == ["Channel_0"]
    skipped = [at(s, "name") for s in sequence(out.summary["skipped"])]
    assert skipped == ["Channel_1", "Channel_2", "Channel_3", "Channel_4"]


def test_a_channel_that_is_no_node_is_described_and_not_listed(tmp_path):
    """The description has a channel the HDF5 hierarchy has no node of (here a null dataspace's), and
    refkv's output leaves it out (formats/h5j/spec.md §8.6
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#86-the-description>)."""
    path = tmp_path / "null.h5j"
    shutil.copyfile(paths.of("h5j").fixtures / "h5j_8bit.h5j", path)
    with h5py.File(path, "r+") as f:
        f["Channels"].create_dataset("Channel_1", data=h5py.Empty("u1"))
    with read(path) as parsed:
        described = [(at(c, "name"), at(c, "unread")) for c in sequence(at(parsed.description, "h5j", "channels"))]
    reason = "a dataset of uint8 of shape [], not bytes of one dimension"
    assert described == [("Channel_0", None), ("Channel_1", reason)]
    out, root = zarrified(path, tmp_path)
    listed = at(root.attrs, "refkv_zarrified", "h5j", "channels")
    assert listed == [{"name": "Channel_0", "path": "Channel_0", "reason": None}]
    assert out.summary["skipped"] == []


def test_a_channel_that_is_no_node_does_not_choose_the_profile(tmp_path):
    """A file whose one channel the HDF5 hierarchy has no node of, an MP4 file in netCDF-4's dataset of
    a dimension without a variable, is the HDF5 profile's, and rejected as a named H5J input
    (formats/h5j/spec.md §8.1
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>)."""
    path = tmp_path / "dimension.h5j"
    shutil.copyfile(paths.of("h5j").fixtures / "h5j_8bit.h5j", path)
    with h5py.File(path, "r+") as f:
        f["Channels/Channel_0"].attrs["CLASS"] = np.bytes_("DIMENSION_SCALE")
        f["Channels/Channel_0"].attrs["NAME"] = np.bytes_("This is a netCDF dimension but not a netCDF variable")
    with read(path) as parsed:
        assert parsed.profile == "hdf5"
    t = planner.open_transport(str(path))
    run = planner.new_run("h5j", t)
    message = "no channel can be zarrified: Channel_0: a netCDF dimension without a variable"
    with pytest.raises(planner.Rejected, match=f"^{re.escape(message)}$"):
        planner.drive(run, t)


def test_the_padding_is_read_past_the_budget_of_attributes(tmp_path):
    """The padding crops a channel also where `/Channels` has more attributes than the HDF5 hierarchy
    keeps, and the padding is not among those kept (formats/h5j/spec.md §8.2
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>)."""
    path = tmp_path / "budget.h5j"
    shutil.copyfile(paths.of("h5j").fixtures / "h5j_8bit.h5j", path)
    with h5py.File(path, "r+", libver="latest") as f:
        g = f["Channels"]
        # each of these is smaller than the padding, and together they pass the budget of 65536 bytes
        g.attrs["pad_right"] = np.array([3], dtype=np.int64)
        for k in range(8000):
            g.attrs[f"{k:x}"] = np.int64(1)
    _, root = zarrified(path, tmp_path)
    assert "pad_right" not in mapping(at(root.attrs, "refkv_zarrified", "h5j", "channels_attributes"))
    assert root.get_array("Channel_0/0").shape == (12, 16, 29)


def test_a_rectilinear_grid_cuts_chunks_at_sync_samples(tmp_path):
    """Groups of 8 pictures (sync samples presented at 0, 8, 16 and 24) in chunks of at most 7: each
    group split, its last picture a chunk of its own, and the last 7 pictures one chunk, since they
    fit one, so the grid along z is rectilinear (formats/h5j/spec.md §8.4
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#84-chunks>)."""
    out, _ = zarrified(paths.of("h5j").fixtures / "h5j_gray10_groups.h5j", tmp_path, 7)
    doc = json.loads(out.bytes_entries["Channel_0/0/zarr.json"])
    assert doc["chunk_grid"] == {"name": "rectilinear",
                                 "configuration": {"kind": "inline", "chunk_shapes": [[7, 1, 7, 1, [7, 2]], 16, 24]}}
    assert doc["shape"] == [30, 16, 23]


@pytest.mark.parametrize("name", ["h5j_reject_no_channel.h5j", "h5j_reject_padding.h5j"])
def test_a_file_of_no_channel_to_present_is_the_hdf5_profiles(name, tmp_path):
    """A file the HDF5 profile takes for an H5J file, by its names, with no channel to present is the
    HDF5 profile's, its channels arrays of bytes (formats/h5j/spec.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#83-checks>); named as the H5J
    profile's input, it is rejected (formats/h5j/conformance/rejects.json)."""
    path = paths.of("h5j").fixtures / name
    _out, root, _ir = shared_zarrified(path, tmp_path, "hdf5")
    with h5py.File(path, "r") as f:
        data = f["Channels/Channel_0"][()]
    assert np.array_equal(ndarray(root.get_array("Channels/Channel_0")[...]), data)


def test_more_channels_than_the_budget_are_refused(tmp_path):
    """A file of 1025 links Channel_<n> passes the budget of channels (formats/h5j/spec.md §8.3
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#83-checks>): taken for an H5J
    file or named as the H5J profile's input, it is refused with the budget's error, naming the
    limit; raised, it is the HDF5 profile's, as none of its channels holds video."""
    path = tmp_path / "many.h5"
    with h5py.File(path, "w", libver="earliest") as f:
        g = f.create_group("Channels")
        for n in range(1025):
            g.create_dataset(f"Channel_{n}", data=np.zeros(4, dtype=np.uint8))
    t = planner.open_transport(str(path))
    message = 'budget: more than 1024 channels (limit "h5j.max_channels")'
    for fmt in ("hdf5", "h5j"):
        run = planner.new_run(fmt, t)
        with pytest.raises(BudgetExceeded, match=f"^{re.escape(message)}$") as e:
            planner.drive(run, t)
        assert e.value.limit == "h5j.max_channels", fmt
    run = planner.new_run("hdf5", t, limits={"h5j.max_channels": 1025})
    planner.drive(run, t)
    assert run.format == "hdf5"


def test_a_channel_past_the_group_budget_refuses_the_file_whichever_profile_takes_it():
    """A file whose one channel's groups of pictures take 9 samples passes `mp4.max_group` at 8: taken
    for an H5J file, unnamed, or named as the H5J profile's input, it is refused with the budget's
    error, naming the limit, and never read as the HDF5 profile's; raised, it is the H5J profile's
    (formats/h5j/spec.md §8.2
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#82-channels>)."""
    path = paths.of("h5j").fixtures / "h5j_gray10_groups.h5j"
    t = planner.open_transport(str(path))
    for fmt in ("hdf5", "h5j"):
        run = planner.new_run(fmt, t, limits={"mp4.max_group": 8})
        with pytest.raises(BudgetExceeded) as e:
            planner.drive(run, t)
        assert e.value.limit == "mp4.max_group", fmt
    with pytest.raises(BudgetExceeded) as e:
        zarrify(str(path), limits={"mp4.max_group": 8})
    assert e.value.limit == "mp4.max_group"
    run = planner.new_run("hdf5", t, limits={"mp4.max_group": 9})
    planner.drive(run, t)
    assert run.format == "h5j"


def test_a_file_named_h5j_that_is_not_one_is_rejected():
    """An HDF5 file with no group Channels of links Channel_<n>, given as the H5J profile's input,
    is rejected (formats/h5j/spec.md §8.1
    <https://github.com/d-v-b/refkv/blob/main/formats/h5j/spec.md#81-choosing-the-profile>)."""
    path = paths.of("hdf5").fixtures / "hdf5_latest.h5"
    t = planner.open_transport(str(path))
    run = planner.new_run("h5j", t)
    message = "not an H5J file: the root has no group Channels of links Channel_<n>"
    with pytest.raises(planner.Rejected, match=f"^{re.escape(message)}$"):
        planner.drive(run, t)
