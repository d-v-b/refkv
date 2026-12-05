"""The FLAC IR: the Rust parser and its schema, the projection (formats/flac/spec.md) and its
virtual shards (spec/zarrify.md §2.1
<https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards>), the
`refkv.stream` codec's FLAC decoder, and the references to the file, on every synthetic file. The
samples are checked against three readings independent of refkv's frame search: STREAMINFO's MD5
of the stream's samples, libsndfile's decoding of the whole file (through soundfile; it
reads 8, 16 and 24 bits, not 12, 20 or 32), and ffmpeg's demuxer and decoder reading the file
(through PyAV), which give every file's samples, those of a file whose MD5 is unknown too."""

import base64
import hashlib
import json

import av
import numpy as np
import paths
import pytest
import soundfile
import zarr
from ir_helpers import zarrified as shared_zarrified
from outputs import zarrified as built_in_output

import refkv
import refkv.zarr
from refkv import _core
from refkv._narrow import at, integer, mapping, ndarray, sequence, string
from refkv.codecs.stream import STREAM_FORMATS, StreamCodec, stream_units
from refkv.pb import Concat, Range
from refkv.policy import crc32c
from refkv.vzip.archive import parse_central_directory, parse_tail

FLACS = sorted(paths.of("flac").fixtures.glob("*.flac"))
ACCEPTED = [p for p in FLACS if "reject" not in p.name]
SOUNDFILE_BITS = (8, 16, 24)


def zarrified(path, tmp_path, shard_frames=None):
    """(the output, the hierarchy's root group, the IR), at most `shard_frames` frames a shard
    (None: the profile's 512); the IR covers the file, which the output references whole (ir_helpers.zarrified)."""
    return shared_zarrified(path, tmp_path, "flac", chunking=_core.Chunking(shard_frames=shard_frames))


def md5(samples: np.ndarray, bits: int) -> str:
    """STREAMINFO's MD5 of `samples` (RFC 9639 §8.2
    <https://www.rfc-editor.org/rfc/rfc9639#section-8.2>): interleaved, each little-endian in
    whole bytes, sign-extended."""
    width = (bits + 7) // 8
    raw = samples.astype({1: "<i1", 2: "<i2", 3: "<i4", 4: "<i4"}[width]).tobytes()
    if width == 3:
        raw = b"".join(raw[k:k + 3] for k in range(0, len(raw), 4))
    return hashlib.md5(raw, usedforsecurity=False).hexdigest()


def ffmpeg(path, bits: int) -> np.ndarray:
    """ffmpeg's decoding of the file (its own demuxer and frame search), shifted back from the
    high bits of 16 or 32: [samples, channels]."""
    with av.open(str(path)) as c:
        frames = [f.to_ndarray() for f in c.decode(audio=0)]
        planar = c.streams.audio[0].format.is_planar
        channels = c.streams.audio[0].channels
    a = np.concatenate([f.T if planar else f.reshape(-1, channels) for f in frames])
    return np.right_shift(a, 8 * a.dtype.itemsize - bits)


# The files PyAV does not decode before 18.0 (measured with 15.0.0 to 19.0.2; 17.1.0 and 18.0.0 have the same
# libavcodec but for its patch version): ffmpeg gives the last frame, then an error of the ID3v1 tag's bytes after
# it, and PyAV raises it, where 18.0 and later keep the frame. Their samples are compared with STREAMINFO's MD5 and
# with libsndfile's.
PYAV_CANNOT = {"flac_id3v1"} if int(av.__version__.partition(".")[0]) < 18 else set()


# the fixtures' cue sheet: a CD's two tracks and its lead-out
CUESHEET = {"catalog": "1234567890123", "lead_in": 88200, "cd": True, "tracks": [
    {"offset": 0, "number": 1, "isrc": "USABC2600001", "audio": True, "pre_emphasis": False,
     "indexes": [{"offset": 0, "number": 1}]},
    {"offset": 2940, "number": 2, "isrc": "", "audio": True, "pre_emphasis": False,
     "indexes": [{"offset": 0, "number": 0}, {"offset": 588, "number": 1}]},
    {"offset": 8820, "number": 170, "isrc": "", "audio": True, "pre_emphasis": False, "indexes": []}]}

# (summary members, root metadata members) each file must have
CASES = {
    "flac_mono_16": ({"sampleRate": 16000, "channels": 1, "bitsPerSample": 16, "blockSize": 1024, "frames": 8,
                      "samples": 8000, "tags": []}, {"blocks": [{"type": "STREAMINFO", "size": 34}]}),
    "flac_stereo_16_seektable": ({"sampleRate": 44100, "channels": 2, "blockSize": 2048},
                                 {"seek_table": {"points": 2, "placeholders": 2},
                                  "vorbis_comment": {"vendor": "refkv fixtures",
                                                     "comments": ["TITLE=A tone", "ARTIST=refkv", "DATE=2026",
                                                                  "COMMENT=Zarrified, not copied"]}}),
    "flac_stereo_24": ({"bitsPerSample": 24, "channels": 2, "blockSize": 1152}, {}),
    "flac_mono_24": ({"bitsPerSample": 24, "sampleRate": 96000, "frames": 2}, {}),
    "flac_blocks": ({"pictures": 3},
                    {"applications": [{"id": "riff", "size": 14}],
                     "cuesheets": [CUESHEET, CUESHEET],
                     "pictures": [{"type": 3, "media_type": "image/png", "description": "Front cover", "width": 4,
                                   "height": 2, "depth": 24, "colors": 0, "size": 88},
                                  {"type": 4, "media_type": "-->", "description": "", "width": 0, "height": 0,
                                   "depth": 0, "colors": 0, "size": 28},
                                  {"type": 0, "media_type": "image/png", "description": "no data", "width": 0,
                                   "height": 0, "depth": 0, "colors": 0, "size": 0}]}),
    "flac_picture_empty": ({"pictures": 1},
                           {"pictures": [{"type": 0, "media_type": "image/png", "description": "no data", "width": 0,
                                          "height": 0, "depth": 0, "colors": 0, "size": 0}]}),
    "flac_id3v2": ({"tags": ["id3v2"]}, {"id3v2": [{"version": [4, 0], "flags": 0, "size": 55, "footer": False}]}),
    "flac_id3v1": ({"tags": ["id3v1"]}, {"id3v1": {"title": "A tone", "artist": "refkv", "album": "Fixtures",
                                                   "year": "2026", "comment": "FLAC", "track": 3, "genre": 12}}),
    "flac_unknown_total": ({"frames": 8, "samples": 8000}, {}),
    "flac_many_frames": ({"frames": 1050, "blockSize": 16}, {}),
    "flac_single_frame": ({"frames": 1, "samples": 220, "blockSize": 220}, {}),
    "flac_bitwise_8": ({"bitsPerSample": 8}, {}),
    "flac_bitwise_12_side": ({"bitsPerSample": 12, "channels": 2}, {}),
    "flac_bitwise_20_mid": ({"bitsPerSample": 20}, {}),
    "flac_bitwise_32": ({"bitsPerSample": 32}, {}),
    "flac_bitwise_uncommon": ({"sampleRate": 11025, "blockSize": 100}, {}),
    "flac_bitwise_streaminfo_codes": ({"sampleRate": 22050, "bitsPerSample": 16}, {}),
    # a variable block size stream whose frames are of one block size (the last shorter): sharded as any other
    "flac_bitwise_variable_equal": ({"blockSize": 64, "frames": 7, "samples": 400}, {}),
}

# the files whose frames are not of one block size: each frame's samples, and the rectilinear grid's lengths
# along time
LISTED = {"flac_bitwise_variable": ([64, 32, 32, 32, 100, 64, 76], [64, [32, 3], 100, 64, 76])}


def test_every_accepted_fixture_has_a_case():
    assert {p.stem for p in ACCEPTED} == set(CASES) | set(LISTED)


@pytest.mark.parametrize("shard_frames", [None, 3])
def test_zarrifies_the_synthetic_files(tmp_path, shard_frames):
    """Each file, in shards of the profile's 512 frames and of 3: the root's metadata and the
    summary; the array, sharded, one frame an inner chunk; its samples, whose MD5 is
    STREAMINFO's and which libsndfile's and ffmpeg's decodings give; each shard's reference, a stream header
    and a frame's range per frame, then its index; the pictures' arrays, their bytes."""
    for name, (summary, members) in CASES.items():
        path = paths.of("flac").fixtures / f"{name}.flac"
        out, root, _ = zarrified(path, tmp_path, shard_frames)
        assert {**out.summary, **summary} == out.summary, name
        meta = mapping(at(root.attrs, "refkv_zarrified", "flac"))
        for k, v in members.items():
            assert meta.get(k) == v, (name, k)
        keys = ["sample_rate", "channels", "bits_per_sample", "block_size", "frames", "samples", "duration",
                "streaminfo", "blocks"]
        keys += [k for k in ("seek_table", "vorbis_comment", "cuesheets", "pictures", "applications", "id3v2", "id3v1")
                 if k in meta]
        assert list(meta) == keys, name
        frames, block, channels = integer(meta["frames"]), integer(meta["block_size"]), integer(meta["channels"])
        bits = integer(meta["bits_per_sample"])
        per = min(shard_frames or 512, frames)
        assert (out.summary["shardFrames"], out.summary["shards"]) == (per, -(-frames // per)), name
        arr = root.get_array("samples")
        got = ndarray(arr[...])
        assert got.shape == (meta["samples"], channels), name
        assert got.dtype == {8: np.int8, 16: np.int16}.get(-(-bits // 8) * 8, np.int32), name
        assert arr.chunks == (block, channels), name
        assert arr.shards == (per * block, channels), name
        # STREAMINFO's MD5 and total of zeros are unknown (RFC 9639 §8.2): libsndfile refuses such a file
        known = at(meta, "streaminfo", "md5") != "0" * 32
        assert md5(got, bits) == at(meta, "streaminfo", "md5") or not known, name
        if bits in SOUNDFILE_BITS and known:
            want, _ = soundfile.read(path, dtype="int32", always_2d=True)
            assert np.array_equal(got, np.right_shift(want, 32 - bits)), name
        if name not in PYAV_CANNOT:
            want = ffmpeg(path, bits)
            assert want.shape == got.shape, name
            assert np.array_equal(got, want), name
        data = path.read_bytes()
        for q in range(-(-frames // per)):
            parts = out.refs[f"samples/c/{q}/0"]
            index = parts[-1]
            assert isinstance(index, bytes)
            assert len(index) == 16 * per + 4
            for k in range(per):
                o, n = np.frombuffer(index[16 * k:16 * k + 16], "<u8").tolist()
                if q * per + k >= frames:
                    assert (o, n) == (2**64 - 1, 2**64 - 1)
                    continue
                head, frame = parts[2 * k], parts[2 * k + 1]
                assert isinstance(head, bytes)
                assert isinstance(frame, tuple)
                fo, fn = frame[-2:]
                units, positions = stream_units(head + data[fo:fo + fn])
                assert positions == [0]
                assert len(units[0]) == fn
                assert n == len(head) + fn
        sizes = [integer(mapping(p)["size"]) for p in sequence(meta.get("pictures", []))]
        assert ("pictures/zarr.json" in out.bytes_entries) == any(sizes), name
        for i, picture in enumerate(sequence(meta.get("pictures", []))):
            size = integer(mapping(picture)["size"])
            if size == 0:
                assert f"pictures/{i}/zarr.json" not in out.bytes_entries
                continue
            pic = ndarray(root.get_array(f"pictures/{i}")[...])
            assert pic.dtype == np.uint8
            assert pic.tobytes() in data
            assert len(pic) == size
        doc = json.loads(out.bytes_entries["samples/zarr.json"])
        assert doc["dimension_names"] == ["time", "channel"]
        sharding = doc["codecs"][0]["configuration"]
        index_codecs = [{"name": "bytes", "configuration": {"endian": "little"}}, {"name": "crc32c"}]
        assert sharding["index_codecs"] == index_codecs
        setup = base64.b64decode(sharding["codecs"][0]["configuration"]["setup"])
        assert setup[:8] == b"fLaC\x80\x00\x00\x22"
        assert len(setup) == 42
        assert set(root.attrs) == {"zarr_conventions", "refkv_zarrified"}


def test_frames_of_different_block_sizes_are_a_rectilinear_grid(tmp_path):
    """A stream whose frames are not of one block size (formats/flac/spec.md §4.1
    <https://github.com/d-v-b/refkv/blob/main/formats/flac/spec.md#41-the-array>): the array,
    unsharded, on a rectilinear grid of a chunk a frame, each a stream header and the frame's range;
    its samples, whose MD5 is STREAMINFO's and which libsndfile's and ffmpeg's decodings give, read
    whole and across frames."""
    for name, (lengths, along) in LISTED.items():
        path = paths.of("flac").fixtures / f"{name}.flac"
        out, root, _ = zarrified(path, tmp_path)
        meta = mapping(at(root.attrs, "refkv_zarrified", "flac"))
        bits, channels = integer(meta["bits_per_sample"]), integer(meta["channels"])
        summary = {"frames": len(lengths), "samples": sum(lengths), "blockSize": lengths[0], "shardFrames": None,
                   "shards": None}
        assert {**out.summary, **summary} == out.summary, name
        assert "joinRanges" not in out.summary, name
        doc = json.loads(out.bytes_entries["samples/zarr.json"])
        assert doc["shape"] == [sum(lengths), channels], name
        grid = {"name": "rectilinear", "configuration": {"kind": "inline", "chunk_shapes": [along, channels]}}
        assert doc["chunk_grid"] == grid, name
        assert [c["name"] for c in doc["codecs"]] == ["refkv.stream"], name
        setup = base64.b64decode(doc["codecs"][0]["configuration"]["setup"])
        assert (setup[:8], len(setup)) == (b"fLaC\x80\x00\x00\x22", 42), name
        got = ndarray(root.get_array("samples")[...])
        assert got.shape == (sum(lengths), channels), name
        assert md5(got, bits) == at(meta, "streaminfo", "md5"), name
        want, _ = soundfile.read(path, dtype="int32", always_2d=True)
        assert np.array_equal(got, np.right_shift(want, 32 - bits)), name
        assert np.array_equal(got, ffmpeg(path, bits)), name
        assert np.array_equal(ndarray(root.get_array("samples")[90:200]), got[90:200]), name
        data = path.read_bytes()
        assert sorted(k for k in out.refs if k.startswith("samples/")) == sorted(
            f"samples/c/{j}/0" for j in range(len(lengths))), name
        for j, n in enumerate(lengths):
            head, frame = out.refs[f"samples/c/{j}/0"]
            assert isinstance(head, bytes)
            assert isinstance(frame, tuple)
            fo, fn = frame[-2:]
            units, positions = stream_units(head + data[fo:fo + fn])
            assert (positions, len(units[0])) == ([0], fn), name
            context = av.CodecContext.create("flac", "r")
            context.extradata = setup[8:]
            decoded = context.decode(av.Packet(units[0])) + context.decode(None)
            assert sum(f.samples for f in decoded) == n, (name, j)


def test_a_read_of_a_few_samples_reads_their_frames(tmp_path):
    """Reading 7 samples of frame 500 of flac_many_frames.flac (frames of 16 samples) reads the
    archive's reference and that frame's bytes, one request; 20 frames, one request of their
    bytes: the shard index tells zarr's sharding codec where they are."""
    path = (paths.of("flac").fixtures / "flac_many_frames.flac").resolve()
    out, _, ir = zarrified(path, tmp_path)
    out.to_store().save_vzip(str(tmp_path / "a.vzip"))
    # frames' (offset, length), from the IR's data elements
    cols = ir.columns()
    kind = np.frombuffer(cols["kind"], np.uint8)
    start, length = np.frombuffer(cols["start"], "<u8"), np.frombuffer(cols["len"], "<u8")
    frames = sorted(zip(start[kind == 2].tolist(), length[kind == 2].tolist(), strict=True))
    stats = refkv.Stats()
    policy = refkv.Policy(prefixes=(path.parent.as_uri() + "/",))
    zs = refkv.zarr.open(str(tmp_path / "a.vzip"), stats=stats, policy=policy)
    root = zarr.open_group(zs, mode="r", zarr_format=3)
    arr = root.get_array("samples")
    stats.reset()
    ndarray(arr[16 * 500 + 3:16 * 500 + 10])
    assert (stats.external_requests, stats.external_bytes) == (1, frames[500][1])
    stats.reset()
    ndarray(arr[16 * 600:16 * 620])
    assert stats.external_requests == 1
    assert stats.external_bytes == sum(n for _, n in frames[600:620])


def references(path) -> dict[str, list[Range]]:
    """The references of an archive, each its ranges."""
    data = path.read_bytes()
    d = parse_tail(data, len(data))
    entries = parse_central_directory(data[d.cd_offset:d.cd_offset + d.cd_size], trust_offsets=True)
    refs = {}
    for k, e in entries.items():
        if e.is_ref and e.ref is not None:
            refs[k] = list(e.ref.parts if isinstance(e.ref, Concat) else [e.ref])
    return refs


def test_checksums_keep_each_frame_its_own_range(tmp_path):
    """With checksums, the shards' ranges are those of the output without (a frame's range is
    never joined to the next frame's: a stream header lies between them, spec/zarrify.md §2.1
    <https://github.com/d-v-b/refkv/blob/main/spec/zarrify.md#21-virtual-shards>), and each range
    of source 0 carries the CRC-32C of its bytes."""
    path = paths.of("flac").fixtures / "flac_blocks.flac"
    _, plain = built_in_output(str(path), "https://data.test/a.flac")
    _, checked = built_in_output(str(path), "https://data.test/a.flac", checksums=True)
    assert plain.refs == checked.refs
    assert (plain.summary["joinRanges"], checked.summary["joinRanges"]) == (True, False)  # the host passed it on
    checked.to_store().save_vzip(str(tmp_path / "a.vzip"))
    data = path.read_bytes()
    refs = references(tmp_path / "a.vzip")
    for k in plain.refs:
        for r in refs[k]:
            if r.data is None:
                assert r.crc32c == crc32c(data[r.offset:r.offset + r.length]), k


def test_the_flac_decoder_rejects_a_setup_that_is_not_streaminfo():
    codec = StreamCodec(format="flac", setup=base64.b64encode(b"fLaC" + bytes(30)).decode())
    with pytest.raises(ValueError, match="a FLAC setup is fLaC and a STREAMINFO block"):
        list(STREAM_FORMATS["flac"](codec, [b""], [0]))


def test_the_flac_decoder_rejects_a_setup_without_its_marker():
    codec = StreamCodec(format="flac", setup=base64.b64encode(b"fLaX" + bytes(38)).decode())
    with pytest.raises(ValueError, match="a FLAC setup is fLaC and a STREAMINFO block"):
        list(STREAM_FORMATS["flac"](codec, [b""], [0]))


def test_the_root_names_the_profile(tmp_path):
    _, root, _ = zarrified(paths.of("flac").fixtures / "flac_mono_16.flac", tmp_path)
    assert string(at(root.attrs, "refkv_zarrified", "profile")) == "flac"
